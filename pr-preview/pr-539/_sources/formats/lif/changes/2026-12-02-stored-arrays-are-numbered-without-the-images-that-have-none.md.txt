Changed 2026-12-02, with no change to any output: a stored array's index counts the arrays its XML
declares, so that an image with no stored array leaves no gap in them
([§9](../spec.md#9-the-description)). A file of such an image before one that has a stored array was
an internal error, and is rejected with the message of the rule the image breaks.
