import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  plugins: [svelte()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "es2020",
  },
  server: {
    port: 5173,
    proxy: {
      "/api": "http://127.0.0.1:3032",
      "/files": "http://127.0.0.1:3032",
      "/mcp": "http://127.0.0.1:3032",
      "/capture": "http://127.0.0.1:3032",
    },
  },
});
