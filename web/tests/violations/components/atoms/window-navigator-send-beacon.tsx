export function send() {
    return window.navigator.sendBeacon('/log', 'x');
}
