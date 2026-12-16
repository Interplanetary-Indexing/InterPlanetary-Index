# web

Site root for the wasm app. Served at `/` (no directory traversal).

## Build

```bash
./web/build.sh
```

This runs `wasm-pack` into `web/pkg/` and links the model + tokenizer from
`crates/ipi-core/models/` into `web/models/` (run the `fetch_*.sh` scripts first
if they're missing). `web/pkg/` and `web/models/` are git-ignored build/runtime
artifacts.

## Run

```bash
python3 -m http.server 8080 --directory web
```

Open <http://localhost:8080/>.

The page auto-fetches `./models/...`, shows a download progress bar, and caches
both files in the browser (Cache API), so later visits are instant. Use the
**Advanced** section to load files by hand or clear the cache.

## Deploy

`web/` is self-contained after `build.sh` (index.html + pkg/ + models/), so it can
be uploaded to any static host as-is. For a large model you may prefer to serve
`models/` from a CDN; then change `MODEL_URL`/`TOKENIZER_URL` in `index.html`.
