# Cli

## Testing

You can test your changes to the `cli` crate by first building the main lineloft binary:

```
cargo build -p lineloft
```

And then building and running the `cli` crate with the following parameters:

```
 cargo run -p cli -- --lineloft ./target/debug/lineloft.exe
```
