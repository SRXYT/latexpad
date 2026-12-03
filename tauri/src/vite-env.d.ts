/// <reference types="vite/client" />

// Lets TypeScript accept `import x from "...?url"` (Vite worker/CSS imports).
declare module "*.css";
