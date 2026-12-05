# A separate C++ indexer builds the Design Database file

slang is C++ and the backend is Rust. Instead of binding them through FFI, a standalone indexer links slang, elaborates a Filelist with its Top, and writes the Design Database to a file (SQLite). The Rust backend only reads that file. This keeps the two languages decoupled. The database can also be cached between sessions and built ahead of time, for example in CI.
