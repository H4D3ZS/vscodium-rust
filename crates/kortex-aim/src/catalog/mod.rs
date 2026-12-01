//! Building and querying a `.aim` catalog.
//!
//! A catalog is three files in one directory:
//!
//! | file           | contents                                          |
//! |----------------|---------------------------------------------------|
//! | `catalog.aim`  | container: chunk table, path heap, gist, payload   |
//! | `catalog.tvim` | turbovec `IdMapIndex` — one vector per chunk       |
//! | `catalog.json` | which embedder built it, and with what settings    |
//!
//! The read path is the part that has to be fast, so it is built around
//! a single memory map: [`Catalog::open`] mmaps the container, decodes
//! the fixed-size chunk table once, and after that resolving a search
//! hit to source text is a slice into the map plus one zstd frame.
//!
//! `catalog.json` exists because the most damaging failure mode in a
//! retrieval system is silent: query with a different embedder than the
//! one that built the index and every score is meaningless noise, but
//! nothing errors. [`Catalog::check_embedder`] turns that into a loud
//! error.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use memmap2::Mmap;
use turbovec::IdMapIndex;

use crate::chunk::SourceChunk;
use crate::embed::{cosine, normalize};
use crate::error::AimError;
use crate::format::{
    align_up, ChunkRecord, Header, CHUNK_RECORD_SIZE, DEFAULT_BIT_WIDTH, FLAG_PAYLOAD_ZSTD,
    FORMAT_VERSION, HEADER_SIZE,
};

/// zstd level. 9 sits near the knee of the ratio/speed curve for source
/// text; compression happens once at index time, so paying a little
/// more here buys a smaller resident payload forever.
const ZSTD_LEVEL: i32 = 9;

/// Container file name within a catalog directory.
pub const CONTAINER_FILE: &str = "catalog.aim";
/// turbovec index file name within a catalog directory.
pub const INDEX_FILE: &str = "catalog.tvim";

/// IVF coarse-index sidecar (optional). See [`crate::ivf`].
pub const IVF_FILE: &str = "catalog.ivf";
/// Below this many chunks, IVF is skipped: the SIMD scan is already instant
/// and partitioning would only cost recall.
pub const IVF_MIN_CHUNKS: usize = 4096;
/// Metadata file name within a catalog directory.
pub const META_FILE: &str = "catalog.json";

/// Sidecar metadata describing how a catalog was built.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CatalogMeta {
    /// [`crate::embed::Embedder::id`] of the embedder that built this
    /// catalog. Must match at query time.
    pub embedder_id: String,
    /// Absolute path of the workspace root the paths are relative to.
    pub root: String,
    pub dim: usize,
    pub bit_width: usize,
    pub chunk_count: usize,
    pub file_count: usize,
    /// Total uncompressed bytes of chunk text indexed. Exceeds the size
    /// of the source files, because chunks overlap.
    pub source_bytes: u64,
    /// Size of the compressed payload section. Compare against
    /// `source_bytes` for the true compression ratio — `container_bytes`
    /// also carries fixed overhead (a `dim * 4` gist, a 128-byte header,
    /// 64 bytes per chunk) that only amortizes on a real workspace.
    pub payload_bytes: u64,
    /// Total bytes the container occupies on disk.
    pub container_bytes: u64,
    pub built_unix_secs: u64,
}

mod builder;
mod lexical;
mod retrieve;
mod search;

pub use builder::CatalogBuilder;
use lexical::parse_dense_embedder_id;
pub use retrieve::{Hit, PageFaultResult, RetrievalConfig};

/// A memory-mapped catalog, ready to query.
pub struct Catalog {
    mmap: Mmap,
    header: Header,
    records: Vec<ChunkRecord>,
    id_to_idx: HashMap<u64, usize>,
    /// Chunk ids grouped by source path, for scoped search.
    path_to_chunks: HashMap<String, Vec<u64>>,
    index: IdMapIndex,
    meta: CatalogMeta,
    /// Optional IVF coarse index (sidecar `catalog.ivf`), memory-mapped. When
    /// present and the corpus is large, search probes only the nearest
    /// partitions (sublinear, disk-resident). Absent → full SIMD scan, so old
    /// catalogs keep working unchanged.
    ivf: Option<crate::ivf::IvfMmap>,
}

impl Catalog {
    /// Open the catalog in `dir`, mapping the container and loading the
    /// turbovec index.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, AimError> {
        let dir = dir.as_ref();
        let container_path = dir.join(CONTAINER_FILE);

        let file = File::open(&container_path)
            .map_err(|e| AimError::io("open container", &container_path, e))?;
        // Safety: the catalog is treated as immutable once written. A
        // concurrent writer truncating the file could fault on access,
        // which is why the indexer writes to a temp directory and
        // renames rather than editing in place.
        let mmap = unsafe { Mmap::map(&file) }
            .map_err(|e| AimError::io("memory-map container", &container_path, e))?;

        let header = Header::decode(&mmap, mmap.len())?;

        let table = &mmap[header.chunk_table_off as usize
            ..(header.chunk_table_off + header.chunk_table_len) as usize];
        let mut records = Vec::with_capacity(header.chunk_count as usize);
        let mut id_to_idx = HashMap::with_capacity(header.chunk_count as usize);
        for i in 0..header.chunk_count as usize {
            let rec = ChunkRecord::decode(&table[i * CHUNK_RECORD_SIZE..])?;
            // Validate the record's slices now, once, so the hot
            // resolve path can index without re-checking.
            let path_end = rec.path_off as u64 + rec.path_len as u64;
            if path_end > header.strings_len {
                return Err(AimError::Corrupt("chunk path range exceeds the path heap"));
            }
            let payload_end = rec.payload_off + rec.payload_len;
            if payload_end > header.payload_len {
                return Err(AimError::Corrupt(
                    "chunk payload range exceeds the payload section",
                ));
            }
            id_to_idx.insert(rec.id, i);
            records.push(rec);
        }

        let index_path = dir.join(INDEX_FILE);
        let index = IdMapIndex::load(&index_path)
            .map_err(|e| AimError::io("load turbovec index", &index_path, e))?;
        if index.len() != records.len() {
            return Err(AimError::Corrupt(
                "turbovec index vector count does not match the container's chunk count",
            ));
        }

        let meta_path = dir.join(META_FILE);
        let meta_bytes = std::fs::read(&meta_path)
            .map_err(|e| AimError::io("read metadata", &meta_path, e))?;
        let meta: CatalogMeta = serde_json::from_slice(&meta_bytes)
            .map_err(|e| AimError::Index(format!("parse {META_FILE}: {e}")))?;

        // Pay turbovec's one-time lazy init now, so the first real query
        // does not eat the rotation-matrix and codebook build.
        index.prepare();

        // Load the IVF sidecar if present; a missing/corrupt one is non-fatal
        // (fall back to full scan) so a catalog is never unusable because of it.
        let ivf = {
            let p = dir.join(IVF_FILE);
            if p.exists() {
                match crate::ivf::IvfMmap::open(&p) {
                    Ok(v) => Some(v),
                    Err(e) => {
                        eprintln!("[kortex_aim] ignoring unreadable {IVF_FILE}: {e}");
                        None
                    }
                }
            } else {
                None
            }
        };

        let mut catalog = Self {
            mmap,
            header,
            records,
            id_to_idx,
            path_to_chunks: HashMap::new(),
            index,
            meta,
            ivf,
        };

        // Built after construction so it can reuse `chunk_path`, which
        // needs the header and records already in place.
        let ids: Vec<u64> = catalog.records.iter().map(|r| r.id).collect();
        for id in ids {
            let path = catalog.chunk_path(id)?.to_string();
            catalog.path_to_chunks.entry(path).or_default().push(id);
        }

        Ok(catalog)
    }

    /// Metadata this catalog was built with.
    pub fn meta(&self) -> &CatalogMeta {
        &self.meta
    }

    /// Embedding dimension.
    pub fn dim(&self) -> usize {
        self.header.dim as usize
    }

    /// Number of indexed chunks.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// True when the catalog holds no chunks.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Fail loudly when the query-time embedder is not the one that
    /// built this catalog.
    ///
    /// Without this the mismatch is silent: scores stay in range, hits
    /// come back, and every one of them is noise.
    pub fn check_embedder(&self, embedder_id: &str) -> Result<(), AimError> {
        if self.meta.embedder_id != embedder_id {
            return Err(AimError::Index(format!(
                "catalog was built with embedder `{}` but the query used `{}`; \
                 scores would be meaningless. Re-run `aim-index` with the same embedder.",
                self.meta.embedder_id, embedder_id
            )));
        }
        Ok(())
    }

    /// The L1 limbic gist: the corpus centroid, as an aligned slice
    /// straight out of the memory map.
    pub fn gist(&self) -> &[f32] {
        let off = self.header.gist_off as usize;
        let len = self.header.dim as usize;
        let bytes = &self.mmap[off..off + len * 4];
        // Safety: `Header::decode` verified `gist_off` is 16-byte
        // aligned and that `gist_len == dim * 4`. The map's base address
        // is page-aligned, so `off` being 16-aligned makes the pointer
        // 4-aligned for f32.
        debug_assert_eq!(bytes.as_ptr().align_offset(std::mem::align_of::<f32>()), 0);
        unsafe { std::slice::from_raw_parts(bytes.as_ptr() as *const f32, len) }
    }

    /// Per-slot inverse document frequency weights, as an aligned slice
    /// straight out of the memory map.
    ///
    /// A query-time embedder must apply these, or its vectors live in a
    /// different space than the indexed ones. [`Self::query_embedder`]
    /// wires that up correctly.
    pub fn idf(&self) -> &[f32] {
        let off = self.header.idf_off as usize;
        let len = self.header.dim as usize;
        let bytes = &self.mmap[off..off + len * 4];
        // Safety: `Header::decode` verified `idf_off` is 16-byte aligned
        // and that `idf_len == dim * 4`, so the pointer is f32-aligned.
        debug_assert_eq!(bytes.as_ptr().align_offset(std::mem::align_of::<f32>()), 0);
        unsafe { std::slice::from_raw_parts(bytes.as_ptr() as *const f32, len) }
    }

    /// An embedder configured to produce vectors in this catalog's
    /// space — right dimension, right IDF weights.
    ///
    /// Always prefer this over constructing a `HashEmbedder` by hand: an
    /// embedder without the catalog's IDF table scores against a
    /// different vector space, and nothing about the resulting numbers
    /// looks wrong.
    pub fn query_embedder(&self) -> crate::embed::HashEmbedder {
        crate::embed::HashEmbedder::with_idf(self.dim(), self.idf().to_vec())
    }

    /// A query-time embedder matching whichever backend built this
    /// catalog, chosen from the recorded `embedder_id`.
    ///
    /// Hash catalogs get the IDF table (as [`Self::query_embedder`]);
    /// dense (`http`) catalogs are reconnected to their embedding server
    /// (URL from `KORTEX_EMBED_SERVER`, else the protocol default). This
    /// is what the proxy MUST use: a catalog built with dense embeddings
    /// is meaningless to a `HashEmbedder`, and every score would be noise.
    pub fn query_embedder_dyn(
        &self,
    ) -> Result<Box<dyn crate::embed::Embedder>, AimError> {
        let id = self.meta.embedder_id.clone();
        if id.starts_with("hash-") {
            return Ok(Box::new(self.query_embedder()));
        }
        // Dense backends record ids of the form "{tag}:{model}-d{dim}".
        if let Some((tag, model)) = parse_dense_embedder_id(&id) {
            let protocol = match tag {
                "lemonade" => crate::embed_http::EmbedProtocol::Lemonade,
                "openai" => crate::embed_http::EmbedProtocol::OpenAi,
                "ollama" => crate::embed_http::EmbedProtocol::Ollama,
                other => {
                    return Err(AimError::Index(format!(
                        "catalog embedder tag `{other}` is not a known dense backend"
                    )))
                }
            };
            let url = std::env::var("KORTEX_EMBED_SERVER")
                .unwrap_or_else(|_| protocol.default_url().to_string());
            let emb =
                crate::embed_http::HttpEmbedder::connect(protocol, &url, model)?;
            if emb.dim() != self.dim() {
                return Err(AimError::DimMismatch {
                    catalog: self.dim(),
                    got: emb.dim(),
                });
            }
            return Ok(Box::new(emb));
        }
        Err(AimError::Index(format!(
            "catalog was built with embedder `{id}`, which is not a dense backend this build can reconnect"
        )))
    }

    /// Line range and token estimate for a chunk, or `None` if the id
    /// is not in this catalog.
    ///
    /// Exposed so an overlay ([`crate::delta::LiveCatalog`]) can build a
    /// [`Hit`] for a base chunk without reaching into private state.
    pub fn chunk_extent(&self, chunk_id: u64) -> Option<(u32, u32, u32)> {
        self.record(chunk_id)
            .ok()
            .map(|r| (r.line_start, r.line_end, r.token_estimate))
    }

    /// Workspace-relative path of a chunk.
    pub fn chunk_path(&self, chunk_id: u64) -> Result<&str, AimError> {
        let rec = self.record(chunk_id)?;
        let start = self.header.strings_off as usize + rec.path_off as usize;
        let bytes = &self.mmap[start..start + rec.path_len as usize];
        std::str::from_utf8(bytes).map_err(|e| AimError::InvalidUtf8 {
            id: chunk_id,
            offset: e.valid_up_to(),
        })
    }

    /// Inflate one chunk: decompress its payload and return the source
    /// text. This is the JIT step — nothing is decompressed until a
    /// search hit asks for it.
    pub fn inflate(&self, chunk_id: u64) -> Result<String, AimError> {
        let rec = self.record(chunk_id)?;
        let start = self.header.payload_off as usize + rec.payload_off as usize;
        let raw = &self.mmap[start..start + rec.payload_len as usize];

        let bytes = if self.header.payload_is_zstd() {
            // Bounding by the recorded length means a corrupt or hostile
            // frame cannot allocate without limit.
            zstd::bulk::decompress(raw, rec.uncompressed_len as usize).map_err(|e| {
                AimError::io(
                    "decompress chunk",
                    PathBuf::from(format!("chunk:{chunk_id}")),
                    e,
                )
            })?
        } else {
            raw.to_vec()
        };

        if bytes.len() != rec.uncompressed_len as usize {
            return Err(AimError::PayloadLengthMismatch {
                id: chunk_id,
                expected: rec.uncompressed_len as usize,
                got: bytes.len(),
            });
        }

        String::from_utf8(bytes).map_err(|e| AimError::InvalidUtf8 {
            id: chunk_id,
            offset: e.utf8_error().valid_up_to(),
        })
    }

    /// Verify the body hash in the header. Not on the open path — it
    /// reads the whole file, which defeats the point of the mmap — but
    /// worth running after a copy or a suspected bad disk.
    pub fn verify_integrity(&self) -> Result<(), AimError> {
        let actual = hash_prefix(&self.mmap[HEADER_SIZE..]);
        if actual != self.header.content_hash {
            return Err(AimError::Corrupt(
                "content hash mismatch: the catalog body does not match its header",
            ));
        }
        Ok(())
    }

    fn record(&self, chunk_id: u64) -> Result<&ChunkRecord, AimError> {
        self.id_to_idx
            .get(&chunk_id)
            .map(|&i| &self.records[i])
            .ok_or(AimError::UnknownChunk(chunk_id))
    }
}

/// First 16 bytes of the blake3 digest.
pub(crate) fn hash_prefix(bytes: &[u8]) -> [u8; 16] {
    let full = blake3::hash(bytes);
    let mut out = [0u8; 16];
    out.copy_from_slice(&full.as_bytes()[..16]);
    out
}
