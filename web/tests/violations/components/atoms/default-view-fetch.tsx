export function load() {
    return document.defaultView?.fetch('/api/project');
}
