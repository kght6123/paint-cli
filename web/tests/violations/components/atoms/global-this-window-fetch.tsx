export function load() {
    return globalThis.window.fetch('/api/project');
}
