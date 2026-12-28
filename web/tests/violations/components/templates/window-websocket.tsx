export function open() {
    return new window.WebSocket('/socket');
}
