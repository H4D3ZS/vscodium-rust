/// Context window by device memory: 4096 under 8 GB (or unknown), else 8192.
/// Phones report a little under nominal memory, hence 7.2 GB (decimal).
int contextSizeFor(int? ramBytes) =>
    ramBytes != null && ramBytes >= 7.2e9 ? 8192 : 4096;
