# The app reads waveforms; it does not simulate, and it does not read FSDB

The app only reads Waveform Files that the user's own flow has already produced (VCD, FST). It never runs a simulator: simulation setups vary too much, and Verdi does not run one either. FSDB is left out because reading it needs Synopsys' licensed reader library. FSDB users convert their files with `fsdb2vcd`.
