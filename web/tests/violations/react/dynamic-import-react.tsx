export async function load() {
    const react = await import('react');
    return react.useReducer;
}
