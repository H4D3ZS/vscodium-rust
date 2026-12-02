# VSCodium Rust website

The project homepage and logo studio live on the `website` branch of
[H4D3ZS/vscodium-rust](https://github.com/H4D3ZS/vscodium-rust).

## Develop

Use Deno 2.9 or later. The dependencies are locked in `deno.lock`.

```sh
deno ci
deno task dev
```

The homepage is available at `/` and the interactive logo studio at `/studio/`.

```sh
deno task check
deno task build
deno task preview
```

## Publish

Run `deno task build:pages` and commit the regenerated `docs/` alongside the
source changes. To preview the build with the GitHub Pages project path, run
`deno task preview --outDir docs --base /vscodium-rust/`.

In the repository's **Settings → Pages**, select **Deploy from a branch**,
choose `website` and `/docs`, and save. The site is served at
[h4d3zs.github.io/vscodium-rust](https://h4d3zs.github.io/vscodium-rust/).
