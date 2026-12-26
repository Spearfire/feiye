import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { fileURLToPath } from "node:url"
import { defineConfig } from "vite"

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    // `npm run dev` in a plain browser talks to feiye-devserver.
    proxy: { "/cmd": "http://127.0.0.1:4317", "/events": "http://127.0.0.1:4317" },
  },
  build: { target: "es2022", chunkSizeWarningLimit: 900 },
})
