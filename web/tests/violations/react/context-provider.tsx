import { createContext } from 'react';

const ThemeContext = createContext('light');

export function Themed() {
    return <ThemeContext.Provider value="dark">x</ThemeContext.Provider>;
}
