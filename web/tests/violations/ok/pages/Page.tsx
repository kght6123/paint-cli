import { loadProject } from '../api/project';
import { Template } from '../components/templates/Template';

export function Page() {
    return fetch('/api/project').then(() => [loadProject, Template]);
}
