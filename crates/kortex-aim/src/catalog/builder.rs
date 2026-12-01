//! Writing a catalog: accumulate chunks and vectors, then serialize.

use super::*;

/// Accumulates chunks and their embeddings, then writes a catalog.
///
/// Vectors are handed to turbovec in a single `add_with_ids` call at
/// write time rather than incrementally, because turbovec freezes its
/// TQ+ per-coordinate calibration on the first add — one batch means the
/// calibration sees the whole corpus.
pub struct CatalogBuilder {
    dim: usize,
    bit_width: usize,
    embedder_id: String,
    root: PathBuf,
    chunks: Vec<SourceChunk>,
    vectors: Vec<f32>,
    file_count: usize,
}

impl CatalogBuilder {
    /// Start a catalog for `root`, embedding with `embedder_id` vectors
    /// of length `dim`.
    pub fn new(root: impl Into<PathBuf>, dim: usize, embedder_id: String) -> Self {
        Self {
            dim,
            bit_width: DEFAULT_BIT_WIDTH,
            embedder_id,
            root: root.into(),
            chunks: Vec::new(),
            vectors: Vec::new(),
            file_count: 0,
        }
    }

    /// Override the turbovec quantizer bit width (2–4).
    pub fn with_bit_width(mut self, bit_width: usize) -> Self {
        self.bit_width = bit_width;
        self
    }

    /// Record that one more source file was visited. Metadata only.
    pub fn note_file(&mut self) {
        self.file_count += 1;
    }

    /// Add a chunk and its embedding.
    ///
    /// The vector must already be L2-normalized — the fault threshold is
    /// interpreted as a cosine similarity, which only holds for unit
    /// vectors.
    pub fn push(&mut self, chunk: SourceChunk, vector: &[f32]) -> Result<(), AimError> {
        if vector.len() != self.dim {
            return Err(AimError::DimMismatch {
                catalog: self.dim,
                got: vector.len(),
            });
        }
        self.chunks.push(chunk);
        self.vectors.extend_from_slice(vector);
        Ok(())
    }

    /// Number of chunks accumulated so far.
    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    /// True when no chunks have been added.
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Write the container, index and metadata into `dir`.
    pub fn write(mut self, dir: impl AsRef<Path>) -> Result<CatalogMeta, AimError> {
        let dir = dir.as_ref();
        if self.chunks.is_empty() {
            return Err(AimError::EmptyCatalog);
        }
        std::fs::create_dir_all(dir).map_err(|e| AimError::io("create catalog directory", dir, e))?;

        let Sections { strings, payload, records, source_bytes } = self.compress_chunks(dir)?;

        // Inverse document frequency, computed over the corpus we just
        // collected, then folded into every vector.
        //
        // Without this, retrieval is actively misleading: a one-word
        // query like "hello" concentrates all its mass on a single
        // feature, so whichever chunk contains that word scores higher
        // (measured 0.40 on a 243k-chunk corpus) than a precise
        // technical query does against the file it names (0.14). IDF
        // pushes ubiquitous features toward zero weight, so a query made
        // only of common words produces a near-zero vector and retrieves
        // nothing — which is the correct answer for "hello".
        let idf = compute_idf(&self.vectors, self.dim);
        apply_idf(&mut self.vectors, self.dim, &idf);

        // L1 limbic gist: the corpus centroid. Cheap global signal for
        // "is this query about this workspace at all", without touching
        // the index.
        let gist = centroid(&self.vectors, self.dim);

        // ---- Offsets --------------------------------------------------
        let mut offset = HEADER_SIZE;
        let chunk_table_off = offset;
        let chunk_table_len = records.len() * CHUNK_RECORD_SIZE;
        offset = align_up(chunk_table_off + chunk_table_len);

        let strings_off = offset;
        offset = align_up(strings_off + strings.len());

        let gist_off = offset;
        let gist_len = self.dim * 4;
        offset = align_up(gist_off + gist_len);

        let idf_off = offset;
        let idf_len = self.dim * 4;
        offset = align_up(idf_off + idf_len);

        let payload_off = offset;
        let total_len = payload_off + payload.len();

        // ---- Body -----------------------------------------------------
        // Assembled first so its hash can go into the header.
        let mut body = vec![0u8; total_len - HEADER_SIZE];
        let put = |body: &mut Vec<u8>, at: usize, bytes: &[u8]| {
            let at = at - HEADER_SIZE;
            body[at..at + bytes.len()].copy_from_slice(bytes);
        };
        for (i, rec) in records.iter().enumerate() {
            put(&mut body, chunk_table_off + i * CHUNK_RECORD_SIZE, &rec.encode());
        }
        put(&mut body, strings_off, &strings);
        put(&mut body, gist_off, &f32_le_bytes(&gist));
        put(&mut body, idf_off, &f32_le_bytes(&idf));
        put(&mut body, payload_off, &payload);

        let header = Header {
            format_version: FORMAT_VERSION,
            flags: FLAG_PAYLOAD_ZSTD,
            dim: self.dim as u32,
            bit_width: self.bit_width as u32,
            chunk_count: records.len() as u64,
            chunk_table_off: chunk_table_off as u64,
            chunk_table_len: chunk_table_len as u64,
            strings_off: strings_off as u64,
            strings_len: strings.len() as u64,
            gist_off: gist_off as u64,
            gist_len: gist_len as u64,
            idf_off: idf_off as u64,
            idf_len: idf_len as u64,
            payload_off: payload_off as u64,
            payload_len: payload.len() as u64,
            built_unix_secs: Header::now_unix_secs(),
            content_hash: hash_prefix(&body),
        };

        let container_path = dir.join(CONTAINER_FILE);
        {
            let mut f = File::create(&container_path)
                .map_err(|e| AimError::io("create container", &container_path, e))?;
            f.write_all(&header.encode())
                .and_then(|_| f.write_all(&body))
                .and_then(|_| f.flush())
                .map_err(|e| AimError::io("write container", &container_path, e))?;
        }

        let ids: Vec<u64> = records.iter().map(|r| r.id).collect();

        // ---- turbovec index -------------------------------------------
        let mut index = IdMapIndex::new(self.dim, self.bit_width)
            .map_err(|e| AimError::Index(format!("{e:?}")))?;
        index
            .add_with_ids(&self.vectors, &ids)
            .map_err(|e| AimError::Index(format!("{e:?}")))?;
        let index_path = dir.join(INDEX_FILE);
        index
            .write(&index_path)
            .map_err(|e| AimError::io("write turbovec index", &index_path, e))?;

        // ---- IVF coarse index (sidecar) -------------------------------
        // Only for large corpora — below IVF_MIN_CHUNKS the SIMD scan is
        // already instant. sqrt(N) partitions is the standard IVF-flat choice.
        // self.vectors are the IDF-weighted, normalized vectors that were
        // indexed, so the IVF partitions live in the same space queries land in.
        if records.len() >= IVF_MIN_CHUNKS {
            let n_parts = (records.len() as f64).sqrt().round() as usize;
            if let Some(ivf) = crate::ivf::IvfIndex::build(&self.vectors, &ids, self.dim, n_parts) {
                let ivf_path = dir.join(IVF_FILE);
                ivf.write(&ivf_path)
                    .map_err(|e| AimError::io("write IVF sidecar", &ivf_path, e))?;
            }
        }

        let meta = CatalogMeta {
            embedder_id: self.embedder_id,
            root: self.root.to_string_lossy().to_string(),
            dim: self.dim,
            bit_width: self.bit_width,
            chunk_count: records.len(),
            file_count: self.file_count,
            source_bytes,
            payload_bytes: payload.len() as u64,
            container_bytes: total_len as u64,
            built_unix_secs: header.built_unix_secs,
        };
        let meta_path = dir.join(META_FILE);
        let meta_json = serde_json::to_vec_pretty(&meta)
            .map_err(|e| AimError::Index(format!("serialize metadata: {e}")))?;
        std::fs::write(&meta_path, meta_json)
            .map_err(|e| AimError::io("write metadata", &meta_path, e))?;

        Ok(meta)
    }
}

fn f32_le_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// The compressed, interned sections derived from the buffered chunks.
struct Sections {
    strings: Vec<u8>,
    payload: Vec<u8>,
    records: Vec<ChunkRecord>,
    source_bytes: u64,
}

impl CatalogBuilder {
    fn compress_chunks(&self, dir: &Path) -> Result<Sections, AimError> {
        // ---- Sections -------------------------------------------------
        // Built in memory in the same order they land on disk, so the
        // running `offset` below is the single source of truth for where
        // each one starts.
        let mut strings: Vec<u8> = Vec::new();
        let mut payload: Vec<u8> = Vec::new();
        let mut records: Vec<ChunkRecord> = Vec::with_capacity(self.chunks.len());
                let mut source_bytes = 0u64;

        // Interning paths keeps the heap at one copy per file rather than
        // one per chunk; with ~10 chunks/file that is most of the heap.
        let mut path_offsets: HashMap<&str, (u32, u32)> = HashMap::new();

        for (i, chunk) in self.chunks.iter().enumerate() {
            let (path_off, path_len) = match path_offsets.get(chunk.path.as_str()) {
                Some(&hit) => hit,
                None => {
                    let entry = (strings.len() as u32, chunk.path.len() as u32);
                    strings.extend_from_slice(chunk.path.as_bytes());
                    path_offsets.insert(chunk.path.as_str(), entry);
                    entry
                }
            };

            let raw = chunk.text.as_bytes();
            source_bytes += raw.len() as u64;
            let compressed = zstd::bulk::compress(raw, ZSTD_LEVEL)
                .map_err(|e| AimError::io("compress chunk", dir.join(CONTAINER_FILE), e))?;

            let id = i as u64;
            records.push(ChunkRecord {
                id,
                path_off,
                path_len,
                payload_off: payload.len() as u64,
                payload_len: compressed.len() as u64,
                uncompressed_len: raw.len() as u32,
                line_start: chunk.line_start,
                line_end: chunk.line_end,
                token_estimate: chunk.token_estimate(),
                hash_prefix: hash_prefix(raw),
            });
            payload.extend_from_slice(&compressed);
        }
        Ok(Sections { strings, payload, records, source_bytes })
    }
}

/// Per-slot inverse document frequency over a flat `n × dim` array.
///
/// "Document frequency" is the number of chunks with a nonzero value in
/// that slot. Uses the standard smoothed form `ln(1 + n/df)`, which is
/// positive for every slot and tends to zero for a feature present in
/// every chunk.
fn compute_idf(flat: &[f32], dim: usize) -> Vec<f32> {
    let mut idf = vec![0f32; dim];
    if dim == 0 || flat.is_empty() {
        return idf;
    }
    let n = (flat.len() / dim) as f32;

    let mut df = vec![0u32; dim];
    for row in flat.chunks_exact(dim) {
        for (slot, value) in row.iter().enumerate() {
            if *value != 0.0 {
                df[slot] += 1;
            }
        }
    }
    for (slot, count) in df.iter().enumerate() {
        // A slot no chunk uses gets the maximum weight rather than a
        // division by zero. It can never match anything anyway, so the
        // value only matters for staying finite.
        idf[slot] = (1.0 + n / (*count).max(1) as f32).ln();
    }
    idf
}

/// Scale every vector by `idf` element-wise and renormalize.
///
/// Renormalizing after weighting is what keeps scores comparable to a
/// cosine. Applying IDF before or after the original normalization is
/// equivalent, since `normalize(w * (v/|v|)) == normalize(w * v)`.
fn apply_idf(flat: &mut [f32], dim: usize, idf: &[f32]) {
    if dim == 0 || idf.len() != dim {
        return;
    }
    for row in flat.chunks_exact_mut(dim) {
        for (value, weight) in row.iter_mut().zip(idf) {
            *value *= *weight;
        }
        normalize(row);
    }
}

/// L2-normalized mean of a flat `n × dim` vector array.
fn centroid(flat: &[f32], dim: usize) -> Vec<f32> {
    let mut acc = vec![0f32; dim];
    if dim == 0 || flat.is_empty() {
        return acc;
    }
    let n = flat.len() / dim;
    for row in flat.chunks_exact(dim) {
        for (a, x) in acc.iter_mut().zip(row) {
            *a += *x;
        }
    }
    for a in acc.iter_mut() {
        *a /= n as f32;
    }
    normalize(&mut acc);
    acc
}
