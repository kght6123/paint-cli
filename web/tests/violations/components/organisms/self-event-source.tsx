export function open() {
    return new self.EventSource('/events');
}
