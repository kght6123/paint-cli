import type { ReactNode } from 'react';
import { use, useReducer, useRef, useSyncExternalStore } from 'react';

export type Props = { children: ReactNode };
export const used = [use, useReducer, useRef, useSyncExternalStore];
