import { defineConfig } from 'vitest/config';

export default defineConfig({
    test: { name: 'e2e', include: ['e2e/**/*.e2e.ts'], testTimeout: 30_000, hookTimeout: 60_000 },
});
