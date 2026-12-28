export function send() {
    return navigator.sendBeacon('/log', 'x');
}
