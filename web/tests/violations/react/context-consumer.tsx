import { createContext } from 'react';

const ThemeContext = createContext('light');

export function Themed() {
    return <ThemeContext.Consumer>{(theme) => theme}</ThemeContext.Consumer>;
}
