import { parseProject } from '../hooks/viewer.ts';
import type { ProjectInfo } from '../hooks/viewer.ts';

/** GET /api/project を読む。失敗や形の違いは、メッセージつきの例外にする（ローダーが error の結果にする） */
export async function fetchProject(): Promise<ProjectInfo> {
    const response = await fetch('/api/project');
    if (!response.ok) throw new Error(`プロジェクトを読み込めませんでした（${response.status}）`);
    const project = parseProject(await response.json());
    if (project === undefined) throw new Error('プロジェクトの形が想定と違います');

    return project;
}
