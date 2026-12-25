import { Link } from '@inertiajs/react';
import { type ReactNode, useEffect, useLayoutEffect, useRef } from 'react';

import { closeRoom, makeRoom, SmoothHeight } from '@/components/motion';
import { Avatar, buttonClasses, Facts } from '@/components/ui';

import { caseTypeLabels, clientPoloLabels, formatTimestampBR, labelFor, shortAreaName } from '../../../i18n/cases';
import { missingCaseNumber } from '../../../i18n/unreadable';
import CaseStatusBadge from '../../erp/CaseStatusBadge';
import { CloseIcon } from '../../ui/icons';
import SealedBadge from '../SealedBadge';
import type { CaseRow } from './CasesTableRow';

/** The panel's room beside the list opens as it comes and closes as it goes, so the list slides. */
function SideRoom({ children }: { children: ReactNode }) {
    const ref = useRef<HTMLElement>(null);
    useLayoutEffect(() => {
        const room = ref.current;
        if (!room) return undefined;
        makeRoom(room, 'inline');
        return () => closeRoom(room, 'inline');
    }, []);
    return (
        <aside
            ref={ref}
            aria-labelledby="case-preview-title"
            className="w-[26.25rem] shrink-0 max-xl:fixed max-xl:top-20 max-xl:right-4 max-xl:z-20 max-xl:max-w-[calc(100vw-2rem)]"
        >
            {/* As wide as the open room from the first frame, so the words never wrap anew on the way. */}
            <div className="max-h-[calc(100dvh-6.5rem)] w-[26.25rem] max-w-[calc(100vw-2rem)] overflow-y-auto rounded-card border border-border bg-surface shadow-elev-1 max-xl:shadow-elev-3 xl:sticky xl:top-20">
                <SmoothHeight>{children}</SmoothHeight>
            </div>
        </aside>
    );
}

/** The row's own data only, so a sealed case reveals nothing the list did not show. */
function CaseFacts({ row, areaLabels }: Pick<Props, 'row' | 'areaLabels'>) {
    const { client_name, client_polo, responsible_name, practice_area, court, updated_at, subject } = row;
    const responsible = responsible_name && (
        <span className="flex items-center gap-2">
            <Avatar name={responsible_name} />
            {responsible_name}
        </span>
    );
    return (
        <Facts
            items={[
                { label: 'Cliente', value: client_name, wide: true },
                { label: 'Polo do cliente', value: client_polo && labelFor(clientPoloLabels, client_polo), wide: true },
                { label: 'Responsável', value: responsible },
                { label: 'Área', value: practice_area && shortAreaName(labelFor(areaLabels, practice_area)) },
                { label: 'Tipo', value: labelFor(caseTypeLabels, row.case_type) },
                row.case_type === 'judicial' && { label: 'Tribunal', value: court },
                { label: 'Assunto', value: subject, wide: true },
                {
                    label: 'Atualizado em',
                    value: <time dateTime={updated_at}>{formatTimestampBR(updated_at)}</time>,
                    wide: true,
                },
            ]}
        />
    );
}

function Keys() {
    const key = 'rounded-md bg-foreground/8 px-1.5 py-0.5 font-mono text-[0.6875rem]';
    return (
        <p className="mt-3 text-center text-xs text-foreground-muted max-lg:hidden">
            <kbd className={key}>↑</kbd> <kbd className={key}>↓</kbd> mudam de processo, <kbd className={key}>Esc</kbd>{' '}
            fecha
        </p>
    );
}

interface Props {
    row: CaseRow;
    areaLabels: Record<string, string>;
    onClose: () => void;
}

function numberOf({ case_number, case_type, has_unreadable_text }: CaseRow): string {
    return case_number ?? (case_type === 'judicial' ? missingCaseNumber(has_unreadable_text) : 'Sem processo judicial');
}

/** Which case this is. The panel opens with the focus on its name, and says the next one as it changes. */
function Identity({ row, onClose }: Pick<Props, 'row' | 'onClose'>) {
    const title = useRef<HTMLHeadingElement>(null);
    useEffect(() => title.current?.focus({ preventScroll: true }), []);
    return (
        <>
            <div className="flex items-start justify-between gap-3">
                <p className="pt-1.5 font-mono text-xs text-foreground-muted">{numberOf(row)}</p>
                <button
                    type="button"
                    aria-label="Fechar resumo"
                    onClick={onClose}
                    className={buttonClasses('ghost', 'sm', '-mt-0.5 -mr-1.5 w-8 !px-0 text-foreground-muted')}
                >
                    <CloseIcon />
                </button>
            </div>
            <h2
                id="case-preview-title"
                ref={title}
                tabIndex={-1}
                aria-live="polite"
                className="mt-1 text-xl leading-snug font-semibold text-foreground outline-none"
            >
                {row.title}
            </h2>
            <div className="mt-3 mb-5 flex flex-wrap items-center gap-2">
                <CaseStatusBadge status={row.status} />
                {row.is_sealed && <SealedBadge />}
            </div>
        </>
    );
}

/**
 * The case on show beside the list. It stays while the person walks the rows, and only its words
 * change. It has nothing the list row does not already have, so a sealed case reveals nothing extra
 * and opening the panel is not a view of the dossier.
 */
export default function CasePreview({ row, areaLabels, onClose }: Props) {
    return (
        <SideRoom>
            <div className="p-5">
                <Identity row={row} onClose={onClose} />
                <CaseFacts row={row} areaLabels={areaLabels} />
                <Link href={`/erp/juridico/cases/${row.id}`} className={buttonClasses('primary', 'md', 'mt-6 w-full')}>
                    Abrir processo
                </Link>
                <Keys />
            </div>
        </SideRoom>
    );
}
