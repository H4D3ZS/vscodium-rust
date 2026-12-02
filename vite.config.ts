import { resolve } from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  plugins: [react(), tailwindcss()],
  input: {
    home: resolve(import.meta.dirname, "index.html"),
    studio: resolve(import.meta.dirname, "studio/index.html"),
  },
  build: {
    modulePreload: { polyfill: false },
  },
});
