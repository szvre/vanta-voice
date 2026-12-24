import { defineConfig } from "vite";
import preact from "@preact/preset-vite";
export default defineConfig({ plugins: [preact()], build: { target: "chrome120", assetsInlineLimit: 0, modulePreload: false } });
