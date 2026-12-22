import { cn } from './cn';

const PARTICLES = new Set(['da', 'das', 'de', 'do', 'dos', 'e']);

/** First and last initials: "Helena Beatriz da Costa" → "HC". */
export function initialsOf(name: string | null | undefined): string {
    const words = (name ?? '').split(/\s+/).filter((word) => /^\p{L}/u.test(word) && !PARTICLES.has(word));
    const [first, last] = [words[0], words.length > 1 ? words[words.length - 1] : undefined];
    return `${first?.[0] ?? ''}${last?.[0] ?? ''}`.toLocaleUpperCase('pt-BR') || '?';
}

const SIZES = { sm: 'size-[1.625rem] text-[0.625rem]', md: 'size-9 text-xs' };

/** A person as initials, beside the name or, with `named`, instead of it. */
export function Avatar({
    name,
    size = 'sm',
    named = false,
    className,
}: {
    name: string;
    size?: keyof typeof SIZES;
    /** No text beside it says who this is, so the initials carry the name. */
    named?: boolean;
    className?: string;
}) {
    const identity = named ? { role: 'img', 'aria-label': name, title: name } : { 'aria-hidden': true };
    return (
        <span
            {...identity}
            className={cn(
                'inline-grid shrink-0 place-items-center rounded-full bg-success-subtle font-semibold tracking-wide text-success-emphasis',
                SIZES[size],
                className,
            )}
        >
            {initialsOf(name)}
        </span>
    );
}
