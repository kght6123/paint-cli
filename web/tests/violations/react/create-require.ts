import { createRequire } from 'node:module';

const react = createRequire(import.meta.url)('react');

export const used = react;
