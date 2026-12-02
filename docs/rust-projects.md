# Rust and Laravel projects

Open the directory containing your application's `Cargo.toml`, then use **Run & Debug → Tasks**. The IDE discovers Cargo tasks for checking, testing, linting, formatting checks and building. The build shortcut runs the default task. Tasks from `.vscode/tasks.json` keep priority, and a matching label replaces a generated task.

Cargo runs from the project directory with its normal toolchain and configuration. Laravel's shared `build-dir` and smaller debug profiles therefore work as configured by the project. **Cargo: Preview Workspace Clean** reports what a workspace-only clean would remove. It leaves the build cache intact. [Laravel development guide](https://laravel.com/rust/docs/development)

## Laravel for Rust

For an application whose manifest depends on `laravel-rust`, the IDE adds these tasks.

- **Laravel: Dev** starts `laravel dev` in the Terminal. When the Laravel CLI is unavailable, the IDE uses `npm run dev` if the project declares the documented dev, server, queue and Vite scripts. The Terminal provides live output and a stop control.
- **Laravel: List Routes** runs `cargo run -- route:list` with the application's Cargo setup.
- **Laravel: Check Frontend Types** and **Laravel: Check Frontend** appear when the corresponding npm scripts exist.

The Laravel CLI and the application's Node, database and other service dependencies are supplied by your project environment. Open the application directory when it lives inside a larger monorepo. For coding agents, keep the project's `AGENTS.md` and `.agents/skills` with the source. Laravel bundles version-matched guides with its crate. [Laravel installation](https://laravel.com/rust/docs) · [Project instructions and version-matched guides](https://laravel.com/rust/docs/development#developing-with-ai-agents)

Rust and React frontend files use the same language services as other Rust and TSX projects. The native HTML, CSS, JSON and YAML servers cover common configuration and web files. Vue and Svelte still need dedicated server integration. [Language server coverage](extensions.md#language-servers) · [Laravel Inertia integration](https://laravel.com/rust/docs/inertia)
