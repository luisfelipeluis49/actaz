import { type ReactNode, useState } from 'react';

import { Unfold } from '../../../motion';
import { Button, cn } from '../../../ui';
import { CloseIcon } from '../../../ui/icons';
import { WIDE } from './FormDialog';

function Plus() {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-4"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
        >
            <path d="M12 5.5v13M5.5 12h13" />
        </svg>
    );
}

type MoreOptionsProps = {
    /** The fields inside and the form's errors: a refused field is never hidden. */
    fields: string[];
    errors: Partial<Record<string, string>>;
    /** What holds while nobody opens it: "Emissão hoje, competência dezembro". */
    summary?: ReactNode;
    children: ReactNode;
};

/** Fields few people need. The button turns into them, and back. */
export function MoreOptions({ fields, errors, summary, children }: MoreOptionsProps) {
    const [asked, setAsked] = useState(false);
    const open = asked || fields.some((name) => errors[name]);
    return (
        <div className={WIDE}>
            <Unfold
                label="Mais opções"
                open={open}
                onOpenChange={setAsked}
                className="rounded-card border border-border"
                trigger={(props) => (
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                        <Button {...props} variant="secondary" size="sm" leadingIcon={<Plus />}>
                            Mais opções
                        </Button>
                        {summary && <span className="text-xs text-foreground-muted">{summary}</span>}
                    </div>
                )}
            >
                {(close) => (
                    <div className="relative grid gap-4 sm:grid-cols-2">
                        {children}
                        <button
                            type="button"
                            aria-label="Fechar mais opções"
                            onClick={close}
                            className={cn(
                                'ax-focus-ring absolute -top-3.5 -right-3.5 grid size-7 cursor-pointer place-items-center rounded-pill',
                                'text-foreground-muted transition-colors hover:bg-foreground/7 hover:text-foreground',
                            )}
                        >
                            <CloseIcon />
                        </button>
                    </div>
                )}
            </Unfold>
        </div>
    );
}
