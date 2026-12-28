import type { ReactNode } from 'react';
import { fitStyle } from '../../hooks/stage.ts';

type Props = { width: number; height: number; children: ReactNode };

/** 絵の縦横比を保って、置き場所いっぱいに収まる舞台。中身は、舞台いっぱいに重ねて置く */
export function Stage({ width, height, children }: Props) {
    return (
        <div className="flex min-h-0 w-full flex-1 items-center justify-center [container-type:size]">
            <div className="relative" style={fitStyle(width, height)}>
                {children}
            </div>
        </div>
    );
}
