export const MAIN_CONTENT_ID = 'conteudo-principal';

/** First focusable element of the shell: jumps over the navigation to the page content. */
export function SkipLink() {
    return (
        <a
            href={`#${MAIN_CONTENT_ID}`}
            className="ax-focus-ring sr-only z-50 rounded-control bg-primary px-4 py-2 text-sm font-medium text-primary-foreground focus:not-sr-only focus:fixed focus:top-3 focus:left-3"
        >
            Ir para o conteúdo principal
        </a>
    );
}
