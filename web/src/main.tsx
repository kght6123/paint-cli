import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './styles.css';

const container = document.getElementById('root');

function App() {
    return (
        <main className="min-h-screen bg-paper p-6 text-ink">
            <h1 className="text-2xl font-bold text-accent">Paint</h1>
        </main>
    );
}

if (container === null) {
    throw new Error('index.html に #root がありません');
}

createRoot(container).render(
    <StrictMode>
        <App />
    </StrictMode>,
);
