import { useRef } from 'react';

import { THEME_LABELS, THEME_PREFERENCES, type ThemePreference } from '../../lib/theme';
import { Thumb, type ThumbTrail } from '../motion/Thumb';
import { cn } from './cn';
import { useTheme } from './ThemeProvider';

const ICONS: Record<ThemePreference, string> = {
    light: 'M12 4V2m0 20v-2m8-8h2M2 12h2m13.66-5.66 1.41-1.41M4.93 19.07l1.41-1.41m0-11.32L4.93 4.93m14.14 14.14-1.41-1.41M12 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10Z',
    dark: 'M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8Z',
    system: 'M4 5h16v11H4zM8 20h8m-4-4v4',
};

function ThemeIcon({ preference }: { preference: ThemePreference }) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-4"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
        >
            <path d={ICONS[preference]} strokeLinecap="round" strokeLinejoin="round" />
        </svg>
    );
}

/**
 * Three-state theme control (Claro, Escuro, Sistema). A labelled group of toggle buttons:
 * the current one has `aria-pressed="true"`. `showLabels={false}` keeps only the icons
 * (each button keeps its accessible name).
 */
export function ThemeToggle({ showLabels = true, className }: { showLabels?: boolean; className?: string }) {
    const { preference, setPreference } = useTheme();
    const trail: ThumbTrail = useRef(null);
    return (
        <div
            role="group"
            aria-label="Tema"
            className={cn('inline-flex gap-1 rounded-pill border border-border bg-surface-subtle p-1', className)}
        >
            {THEME_PREFERENCES.map((option) => (
                <button
                    key={option}
                    type="button"
                    aria-pressed={preference === option}
                    aria-label={showLabels ? undefined : THEME_LABELS[option]}
                    onClick={() => setPreference(option)}
                    className={cn(
                        'ax-focus-ring relative inline-flex items-center rounded-pill px-3 py-1.5 text-sm font-medium transition-colors',
                        preference === option ? 'text-foreground' : 'text-foreground-muted hover:text-foreground',
                    )}
                >
                    {preference === option && (
                        <Thumb trail={trail} className="absolute inset-0 rounded-pill bg-surface shadow-elev-1" />
                    )}
                    <span className="relative z-1 inline-flex items-center gap-1.5">
                        <ThemeIcon preference={option} />
                        {showLabels && <span>{THEME_LABELS[option]}</span>}
                    </span>
                </button>
            ))}
        </div>
    );
}
