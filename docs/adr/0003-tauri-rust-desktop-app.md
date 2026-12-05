# Desktop app: Tauri shell, Rust backend, web frontend

Sources and Waveform Files can be several GB on local disk, so parsing and querying run natively in Rust (reusing `wellen` for VCD/FST). The UI is a web frontend drawn on canvas, hosted in Tauri. A pure web app would struggle with local multi-GB files, and a VS Code extension would constrain the multi-pane, linked layout.
