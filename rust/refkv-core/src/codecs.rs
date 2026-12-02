//! The Zarr codecs of a chain of the IR's codecs (spec/stored-array.md §3
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#3-codecs>): the one place where an
//! encoding the source uses becomes codecs a Zarr reader decodes it with. A projection gives what
//! the chain leaves to its declarations and to the unit's own stream ([`Context`]), and gets the
//! codecs ([`zarr`]) and the count of the unit's first bytes that they do not read ([`trim`]).
//!
//! It has the codecs of the formats whose projections read their stored arrays (MRC and CZI); a
//! chain with another is an internal error, not a rejection: a projection asks only for chains its
//! format's parser makes.

use crate::array::{Codec, Param};
use crate::error::{Error, Res};
use crate::out::{bytes_codec, GZIP_LEVEL};
use serde_json::{json, Value as J};

/// What the codecs depend on that the chain does not say.
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    /// the bytes of one element as the projection types it (a pair of `int16` is 4)
    pub item: u64,
    /// the byte order of its values
    pub endian: &'a str,
    pub stream: Stream,
}

/// What a unit's own stream says, which the chain leaves to whoever reads it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stream {
    /// of `jpeg`: whether its frame is lossless (SOF3)
    pub lossless: bool,
    /// of `czi_zstd1`: whether its header says hi-lo byte packing, and the header's bytes, which
    /// come before the Zstandard frame
    pub hi_lo: bool,
    pub header: u64,
}

fn value<'a>(c: &'a Codec, name: &str) -> Res<&'a J> {
    match c.parameters.get(name) {
        Some(Param::Value(v)) => Ok(v),
        _ => Err(Error::internal(format!("the codec {} has no value of {name}", c.name))),
    }
}

fn number(c: &Codec, name: &str) -> Res<u64> {
    value(c, name)?.as_u64().ok_or_else(|| Error::internal(format!("{name} of the codec {} is no count", c.name)))
}

/// The count `name` of the chain's codec `codec`; None where the chain has no such codec.
pub fn count(chain: &[Codec], codec: &str, name: &str) -> Res<Option<u64>> {
    chain.iter().find(|c| c.name == codec).map(|c| number(c, name)).transpose()
}

/// The first bytes of a unit of `chain` that its Zarr codecs do not read.
pub fn trim(chain: &[Codec], stream: &Stream) -> u64 {
    if chain.iter().any(|c| c.name == "czi_zstd1") { stream.header } else { 0 }
}

/// The Zarr codecs of `chain`, in Zarr's order, which is the chain's, from the array's bytes on: no
/// `transpose`, which depends on the projection's axes. A chain whose first codec takes elements to
/// bytes itself (`lsb_first`, `jpeg`, `jpegxr`) has no `bytes` codec.
pub fn zarr(chain: &[Codec], context: &Context) -> Res<Vec<J>> {
    let Context { item, endian, stream } = *context;
    let mut out = Vec::new();
    if !chain.first().is_some_and(|c| matches!(c.name.as_str(), "lsb_first" | "jpeg" | "jpegxr")) {
        out.push(bytes_codec(item, endian));
    }
    for c in chain {
        match c.name.as_str() {
            // zarr-extensions' `packbits`, bit packing (not TIFF's PackBits), of each value's low bits
            "lsb_first" => {
                let bits = number(c, "bits")?;
                let last = bits.checked_sub(1).ok_or_else(|| Error::internal("values of no bits"))?;
                out.push(json!({"name": "packbits", "configuration": {"padding_encoding": "none", "last_bit": last}}));
            }
            "skip" => match number(c, "length")? {
                0 => {}
                n => out.push(json!({"name": "refkv.skip", "configuration": {"length": n}})),
            },
            "gzip" => out.push(json!({"name": "gzip", "configuration": {"level": GZIP_LEVEL}})),
            "zstd" => out.push(zstd()),
            "czi_zstd1" => {
                if stream.hi_lo {
                    out.push(json!({"name": "numcodecs.shuffle", "configuration": {"elementsize": 2}}));
                }
                out.push(zstd());
            }
            // CZI's, whose streams imagecodecs reads: TIFF's convention writes `refkv.tiff_lzw`
            "tiff_lzw" => out.push(json!({"name": "imagecodecs_lzw"})),
            "jpeg" => out.push(json!({"name": if stream.lossless { "imagecodecs_ljpeg" } else { "imagecodecs_jpeg" }})),
            "jpegxr" => out.push(json!({"name": "imagecodecs_jpegxr"})),
            name => return Err(Error::internal(format!("no Zarr codec for the IR's codec {name}"))),
        }
    }
    Ok(out)
}

fn zstd() -> J {
    json!({"name": "zstd", "configuration": {"level": 0, "checksum": false}})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codec(name: &str, parameter: Option<(&str, u64)>) -> Codec {
        Codec { name: name.into(), parameters: parameter.into_iter().map(|(k, v)| (k.to_string(), Param::Value(json!(v)))).collect() }
    }

    fn names(chain: &[Codec], item: u64, stream: Stream) -> (Vec<String>, u64) {
        let e = zarr(chain, &Context { item, endian: "big", stream }).unwrap();
        (e.iter().map(|c| c["name"].as_str().unwrap().to_string()).collect(), trim(chain, &stream))
    }

    /// Each chain's codecs, and the bytes of the unit before them.
    #[test]
    fn a_chains_zarr_codecs() {
        let lossless = Stream { lossless: true, ..Stream::default() };
        let packed = Stream { hi_lo: true, header: 3, ..Stream::default() };
        let cases: [(&[(&str, Option<(&str, u64)>)], Stream, &[&str], u64); 10] = [
            (&[], Stream::default(), &["bytes"], 0),
            (&[("lsb_first", Some(("bits", 4)))], Stream::default(), &["packbits"], 0),
            (&[("skip", Some(("length", 1024))), ("gzip", None)], Stream::default(), &["bytes", "refkv.skip", "gzip"], 0),
            (&[("skip", Some(("length", 0))), ("gzip", None)], Stream::default(), &["bytes", "gzip"], 0),
            (&[("tiff_lzw", None)], Stream::default(), &["bytes", "imagecodecs_lzw"], 0),
            (&[("zstd", None)], Stream::default(), &["bytes", "zstd"], 0),
            (&[("czi_zstd1", None)], packed, &["bytes", "numcodecs.shuffle", "zstd"], 3),
            (&[("czi_zstd1", None)], Stream { header: 1, ..Stream::default() }, &["bytes", "zstd"], 1),
            (&[("jpeg", None)], Stream::default(), &["imagecodecs_jpeg"], 0),
            (&[("jpeg", None)], lossless, &["imagecodecs_ljpeg"], 0),
        ];
        for (chain, stream, want, trim) in cases {
            let chain: Vec<Codec> = chain.iter().map(|&(n, p)| codec(n, p)).collect();
            assert_eq!(names(&chain, 2, stream), (want.iter().map(|n| n.to_string()).collect(), trim), "{chain:?}");
        }
    }

    /// The configurations that depend on the context and on a parameter.
    #[test]
    fn a_chains_configurations() {
        let of = |chain: &[Codec], item| zarr(chain, &Context { item, endian: "big", stream: Stream::default() }).unwrap();
        assert_eq!(of(&[], 2), vec![json!({"name": "bytes", "configuration": {"endian": "big"}})]);
        assert_eq!(of(&[], 1), vec![json!({"name": "bytes"})]);
        assert_eq!(of(&[codec("lsb_first", Some(("bits", 4)))], 1), vec![json!({"name": "packbits", "configuration": {"padding_encoding": "none", "last_bit": 3}})]);
    }

    #[test]
    fn a_count_of_a_chains_codec() {
        let chain = [codec("skip", Some(("length", 9))), codec("gzip", None)];
        assert_eq!(count(&chain, "skip", "length"), Ok(Some(9)));
        assert_eq!(count(&chain, "lsb_first", "bits"), Ok(None));
    }

    #[test]
    fn a_codec_with_no_zarr_codec_is_refused() {
        let e = zarr(&[codec("lerc", None)], &Context { item: 2, endian: "little", stream: Stream::default() });
        assert_eq!(e, Err(Error::internal("no Zarr codec for the IR's codec lerc")));
    }

    #[test]
    fn a_codec_without_its_parameter_is_refused() {
        let e = zarr(&[codec("skip", None)], &Context { item: 2, endian: "little", stream: Stream::default() });
        assert_eq!(e, Err(Error::internal("the codec skip has no value of length")));
    }
}
