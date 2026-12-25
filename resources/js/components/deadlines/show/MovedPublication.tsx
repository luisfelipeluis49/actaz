import { Link, router } from '@inertiajs/react';
import { useState } from 'react';

import { Button, buttonClasses, Notice } from '../../ui';
import { CancelDialog } from './ChangeDialogs';
import { type DeadlineDetail, deadlinePath } from './types';

/** The publication the deadline came from is on another case now (#519). It never says which one. */
export interface Moved {
    /** The full warning; a filed or met deadline only says that the portal holds it back. */
    warns: boolean;
    held_from_portal: boolean;
    publication_href: string | null;
    can_confirm: boolean;
}

function ConfirmButton({ deadline }: { deadline: DeadlineDetail }) {
    const [saving, setSaving] = useState(false);
    const confirm = () =>
        router.post(
            `${deadlinePath(deadline.id)}/publicacao-movida/conferencia`,
            {},
            {
                preserveScroll: true,
                onStart: () => setSaving(true),
                onFinish: () => setSaving(false),
            },
        );
    return (
        <Button size="sm" onClick={confirm} loading={saving} loadingLabel="Salvando…">
            Conferi: o prazo fica neste processo
        </Button>
    );
}

/** The ways to act on a deadline that does not belong here. */
function Repairs({ deadline, href, canChange }: { deadline: DeadlineDetail; href: string | null; canChange: boolean }) {
    const [cancelling, setCancelling] = useState(false);
    const secondary = buttonClasses('secondary', 'sm');
    return (
        <>
            {canChange && (
                <>
                    <Link href={`${deadlinePath(deadline.id)}/correcao`} className={secondary}>
                        Corrigir o prazo
                    </Link>
                    <Button variant="secondary" size="sm" onClick={() => setCancelling(true)}>
                        Cancelar o prazo…
                    </Button>
                </>
            )}
            {href && (
                <Link href={href} className={secondary}>
                    Criar no novo processo, pela publicação
                </Link>
            )}
            {cancelling && <CancelDialog deadline={deadline} onClose={() => setCancelling(false)} />}
        </>
    );
}

type Props = {
    deadline: DeadlineDetail;
    moved: Moved | null;
    canChange: boolean;
};

export function MovedPublication({ deadline, moved, canChange }: Props) {
    if (!moved) return null;
    const title = moved.warns
        ? 'A publicação deste prazo foi movida para outro processo'
        : 'O portal do cliente não mostra este prazo';
    const why = moved.warns
        ? 'O prazo continua neste processo, com a mesma data. Confira se ele é daqui.'
        : 'A publicação dele foi movida para outro processo e ninguém conferiu ainda.';
    return (
        <Notice tone="warning" role="alert" title={title}>
            <p className="mt-1">{why}</p>
            {moved.warns && moved.held_from_portal && (
                <p className="mt-1">
                    Enquanto ninguém conferir, o portal do cliente deste processo não mostra o prazo.
                </p>
            )}
            <div className="mt-3 flex flex-wrap gap-2">
                {moved.can_confirm && <ConfirmButton deadline={deadline} />}
                {moved.warns && <Repairs deadline={deadline} href={moved.publication_href} canChange={canChange} />}
            </div>
        </Notice>
    );
}
