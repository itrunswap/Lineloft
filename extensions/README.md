# Lineloft Extensions

This directory contains extensions for Lineloft that are largely maintained by the Lineloft team. They currently live in the Lineloft repository for ease of maintenance.

If you are looking for the Lineloft extension registry, see the [`zed-industries/extensions`](https://github.com/zed-industries/extensions) repo.

## Structure

Currently, Lineloft includes support for a number of languages without requiring installing an extension. Their grammars, queries, and configs can be found under [`crates/grammars/src`](https://github.com/zed-industries/zed/tree/main/crates/grammars/src), and their language server adapters under [`crates/languages/src`](https://github.com/zed-industries/zed/tree/main/crates/languages/src).

Support for all other languages is done via extensions. This directory ([extensions/](https://github.com/zed-industries/zed/tree/main/extensions/)) contains some of the officially maintained extensions. These extensions use the same [lineloft_extension_api](https://docs.rs/zed_extension_api/latest/zed_extension_api/) available to all [Lineloft Extensions](https://zed.dev/extensions) for providing [language servers](https://github.com/itrunswap/Lineloft/blob/main/docs/src/extensions/languages.md#language-servers), [tree-sitter grammars](https://github.com/itrunswap/Lineloft/blob/main/docs/src/extensions/languages.md#grammar) and [tree-sitter queries](https://github.com/itrunswap/Lineloft/blob/main/docs/src/extensions/languages.md#tree-sitter-queries).

You can find the other officially maintained extensions in the [zed-extensions organization](https://github.com/zed-extensions).

## Dev Extensions

See the docs for [Developing an Extension Locally](https://github.com/itrunswap/Lineloft/blob/main/docs/src/extensions/developing-extensions.md#developing-an-extension-locally) for how to work with one of these extensions.
