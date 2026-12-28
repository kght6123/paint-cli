export function open() {
    return new EventSource('/events');
}
