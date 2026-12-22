/**
 * The columns of the case list. As the list narrows (a small window, the panel opening at its side)
 * they close one after another, each by exactly the width the list loses, so the case and the
 * columns before the closing one never move. A column without room for its words is already blank.
 * Widths are measured on the list itself (`cqw`), so it never scrolls sideways.
 */
export const COLUMNS = {
    client: {
        label: 'Cliente',
        width: 'clamp(0rem, 100cqw - 26.25rem, 11.5rem + clamp(0rem, (100cqw - 62rem) * 0.2, 4.5rem))',
        words: 'opacity-0 @min-[34.25rem]:opacity-100',
    },
    area: {
        label: 'Área',
        width: 'clamp(0rem, 100cqw - 54.5rem, 7.5rem + clamp(0rem, (100cqw - 62rem) * 0.07, 2.25rem))',
        words: 'opacity-0 @min-[60.5rem]:opacity-100',
    },
    responsible: {
        label: 'Responsável',
        width: 'clamp(0rem, 100cqw - 37.75rem, 10.5rem + clamp(0rem, (100cqw - 62rem) * 0.08, 2.5rem))',
        words: 'opacity-0 @min-[45.75rem]:opacity-100',
    },
    status: { label: 'Situação', width: '6.75rem', words: '' },
    updated: {
        label: 'Atualizado',
        width: 'clamp(0rem, 100cqw - 48.25rem, 6.25rem)',
        words: 'opacity-0 @min-[54rem]:opacity-100',
    },
} as const;

export type ColumnName = keyof typeof COLUMNS;
