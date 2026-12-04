//! Forms: what a `data` or a `derived` element's bytes are, or that an object is described in
//! place (design/IR.md §2
//! <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>). The core computes
//! on the recipe and on a derived element's transform and sizes; the JSON text of a form
//! ([`Form::text`]) is only what a host or a test sees.

use super::transform::Transform;
use serde_json::{json, Value as J};
use std::collections::HashMap;

/// A part of a recipe, relative to its element's first byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecipePart {
    /// `["src", offset, length]`: bytes from an offset, to the element's end when `length` is None
    Src { offset: u64, length: Option<u64> },
    /// `["rows", offset, stride, length, count]`: `count` runs of `length` bytes, the first at
    /// `offset`, each `stride` bytes after the one before
    Rows { offset: u64, stride: u64, length: u64, count: u64 },
    /// `["shared", k]`: the IR's shared byte string `k`
    Shared(u32),
}

/// The form of an element, or of an object described in place.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    /// An object of a store described in place (design/IR.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): its leaves partition
    /// it as a held object's do, but the table does not hold its bytes; they are its own source's,
    /// which a reader reads as it reads a file IR's source 0 (a SAFE band file, read in ranges).
    InPlace,
    /// A `data` element: the bytes of its unit, and, as its format gives them, the unit's geometry
    /// and codec in the source's own terms, as JSON text. Nothing in the core reads those two: they
    /// go once the stored arrays state them (d-v-b/refkv#459, step 10b).
    Data { geometry: Option<String>, codec: Option<String>, recipe: Vec<RecipePart> },
    /// A `derived` element: what its bytes are made into; how many of its bytes precede the stream
    /// (`skip`), how many bytes of what it makes hold values (`prefix`), and how many it makes,
    /// where each is known.
    Derived { transform: Transform, skip: Option<u64>, prefix: Option<u64>, size: Option<u64> },
}

impl Form {
    /// A `data` element of a geometry and a codec, each where its format gives one, read by `recipe`.
    pub fn data(geometry: Option<J>, codec: Option<J>, recipe: Vec<RecipePart>) -> Form {
        Form::Data { geometry: geometry.map(|j| j.to_string()), codec: codec.map(|j| j.to_string()), recipe }
    }

    /// A `data` element read whole.
    pub fn whole(geometry: Option<J>, codec: Option<J>) -> Form {
        Form::data(geometry, codec, vec![RecipePart::WHOLE])
    }

    /// A `data` element read whole, which its format says no more of.
    pub fn bytes() -> Form {
        Form::whole(None, None)
    }

    /// A `derived` element of `transform`, with none of the sizes known.
    pub const fn derived(transform: Transform) -> Form {
        Form::Derived { transform, skip: None, prefix: None, size: None }
    }

    /// The recipe, of a `data` element.
    pub fn recipe(&self) -> Option<&[RecipePart]> {
        match self {
            Form::Data { recipe, .. } => Some(recipe),
            _ => None,
        }
    }

    /// The form with each shared byte string `k` of its recipe named `map[k]`, for a graft.
    pub fn renumbered(&self, map: &[u32]) -> Form {
        let mut form = self.clone();
        if let Form::Data { recipe, .. } = &mut form {
            for step in recipe {
                if let RecipePart::Shared(k) = step {
                    *k = map.get(*k as usize).copied().unwrap_or(*k);
                }
            }
        }
        form
    }

    /// The form as JSON text.
    pub fn text(&self) -> String {
        match self {
            Form::InPlace => json!({"bytes": "source"}).to_string(),
            Form::Data { geometry, codec, recipe } => {
                let steps = J::Array(recipe.iter().map(RecipePart::json).collect());
                let mut members = Vec::new();
                members.extend(geometry.as_ref().map(|g| format!("\"geometry\":{g}")));
                members.extend(codec.as_ref().map(|c| format!("\"codec\":{c}")));
                members.push(format!("\"recipe\":{steps}"));
                format!("{{{}}}", members.join(","))
            }
            Form::Derived { transform, skip, prefix, size } => {
                let mut form = json!({"transform": transform.name()});
                for (name, n) in [("skip", skip), ("prefix", prefix), ("size", size)] {
                    if let Some(n) = n {
                        form[name] = json!(n);
                    }
                }
                form.to_string()
            }
        }
    }
}

impl RecipePart {
    /// The whole element, from its first byte to its end.
    pub const WHOLE: RecipePart = RecipePart::Src { offset: 0, length: None };

    fn json(&self) -> J {
        match *self {
            RecipePart::Src { offset, length } => json!(["src", offset, length]),
            RecipePart::Rows { offset, stride, length, count } => json!(["rows", offset, stride, length, count]),
            RecipePart::Shared(k) => json!(["shared", k]),
        }
    }
}

/// An IR's forms, each stored once, by id.
#[derive(Default, Clone)]
pub struct Forms {
    map: HashMap<Form, u32>,
    pub list: Vec<Form>,
}

impl Forms {
    pub fn id(&mut self, form: &Form) -> u32 {
        if let Some(&i) = self.map.get(form) {
            return i;
        }
        let i = self.list.len() as u32;
        self.list.push(form.clone());
        self.map.insert(form.clone(), i);
        i
    }

    pub fn get(&self, i: u32) -> &Form {
        &self.list[i as usize]
    }

    /// The bytes the forms hold, for the IR's estimate of its memory (`Ir::memory`).
    pub fn bytes(&self) -> usize {
        self.list.iter().map(|f| f.text().len() + 48).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Ir, NO_INDEX};

    /// Each form's text: its members in one order, whatever the format, and none that it lacks.
    #[test]
    fn a_forms_text() {
        let recipe = vec![RecipePart::Src { offset: 0, length: Some(2) }, RecipePart::Shared(3), RecipePart::Rows { offset: 1, stride: 9, length: 4, count: 5 }];
        let cases = [
            (Form::InPlace, r#"{"bytes":"source"}"#),
            (Form::bytes(), r#"{"recipe":[["src",0,null]]}"#),
            (Form::whole(None, Some(json!("jpeg2000-tile-part"))), r#"{"codec":"jpeg2000-tile-part","recipe":[["src",0,null]]}"#),
            (
                Form::data(Some(json!({"shape": [2, 3]})), Some(json!({"endian": "big"})), recipe),
                r#"{"geometry":{"shape":[2,3]},"codec":{"endian":"big"},"recipe":[["src",0,2],["shared",3],["rows",1,9,4,5]]}"#,
            ),
            (Form::derived(Transform::Gzip), r#"{"transform":"gzip"}"#),
            (
                Form::Derived { transform: Transform::Nd2LvZlib, skip: Some(12), prefix: None, size: Some(7) },
                r#"{"transform":"nd2-lv-zlib","skip":12,"size":7}"#,
            ),
            (
                Form::Derived { transform: Transform::Deflate, skip: None, prefix: Some(80), size: Some(9) },
                r#"{"transform":"deflate","prefix":80,"size":9}"#,
            ),
        ];
        for (form, text) in cases {
            assert_eq!(form.text(), text);
        }
    }

    /// A graft's map names the shared strings anew, and no other number of the form.
    #[test]
    fn renumbering_changes_the_shared_strings_alone() {
        let form = |k| Form::data(Some(json!({"shape": [0, 1]})), None, vec![RecipePart::Src { offset: 1, length: Some(0) }, RecipePart::Shared(k)]);
        assert_eq!(form(1).renumbered(&[5, 6]), form(6));
        assert_eq!(Form::derived(Transform::Gzip).renumbered(&[5]), Form::derived(Transform::Gzip));
    }

    /// A graft's forms name the store's shared strings, whose numbers are not the file's.
    #[test]
    fn a_grafts_forms_name_the_stores_shared_strings() {
        let mut store = Ir::new_store();
        let o = store.listing(&[("a".into(), 4), ("b".into(), 4)]).unwrap();
        for (under, bytes, number) in [(o[0], b"one", 0), (o[1], b"two", 1)] {
            let mut file = Ir::new(4);
            let form = Form::data(None, None, vec![RecipePart::Shared(file.share(bytes)), RecipePart::WHOLE]);
            let e = file.data(0, "data", NO_INDEX, 0, (0, 4), &form).unwrap();
            let at = store.graft(&file, under).unwrap();
            assert_eq!(store.form(at[e as usize]).unwrap().recipe().unwrap()[0], RecipePart::Shared(number));
            assert_eq!(store.shared[number as usize], bytes);
        }
    }

    #[test]
    fn equal_forms_have_one_id() {
        let mut forms = Forms::default();
        let ids = [Form::bytes(), Form::InPlace, Form::bytes()].map(|f| forms.id(&f));
        assert_eq!(ids, [0, 1, 0]);
        assert_eq!(forms.get(1), &Form::InPlace);
    }
}
