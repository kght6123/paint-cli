export async function load() {
    const dom = await import('react-dom');
    return dom.flushSync;
}
