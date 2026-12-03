---
title: Env
description: "Configure Env language support in Lineloft, including file type detection and highlighting."
---

# Env

Env support is available natively in Lineloft.

- Tree-sitter: [tree-sitter/tree-sitter-bash](https://github.com/tree-sitter/tree-sitter-bash)

Lineloft recognizes `.env` and `.env.*` files as Env. Files named `.envrc` are [Shell Script](./sh.md), because [`direnv`](https://direnv.net) executes them as shell.

## Configuration

Env files are highlighted but no language server is started for them. To run shell tooling on them, map them to Shell Script in your Lineloft settings.json:

```json [settings]
  "file_types": {
    "Shell Script": [".env", ".env.*"]
  },
```

To recognize other file names as Env files:

```json [settings]
  "file_types": {
    "Env": ["*.dotenv"]
  },
```

## See also:

- [Lineloft Docs: Language Support: Shell Script](./sh.md)
