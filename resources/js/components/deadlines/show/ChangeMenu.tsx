import { useState } from 'react';

import { Button, Menu } from '../../ui';
import { CancelDialog, SetDateDialog } from './ChangeDialogs';
import type { HandBasisOption } from './changes';
import { type DeadlineDetail, deadlinePath } from './types';

/** What repairs a wrong deadline: count it again, set the date of a decision, or cancel it (#519). */
export function ChangeMenu({ deadline, bases }: { deadline: DeadlineDetail; bases: HandBasisOption[] }) {
    const [dialog, setDialog] = useState<'date' | 'cancel' | null>(null);
    const shared = { deadline, onClose: () => setDialog(null) };
    return (
        <>
            <Menu
                label="Alterar prazo"
                trigger={<Button variant="secondary">Alterar</Button>}
                items={[
                    { label: 'Corrigir dados e recalcular', href: `${deadlinePath(deadline.id)}/correcao` },
                    { label: 'Alterar data por decisão…', onSelect: () => setDialog('date') },
                    {
                        label: 'Cancelar prazo…',
                        tone: 'danger',
                        separated: true,
                        onSelect: () => setDialog('cancel'),
                    },
                ]}
            />
            {dialog === 'date' && <SetDateDialog {...shared} bases={bases} />}
            {dialog === 'cancel' && <CancelDialog {...shared} />}
        </>
    );
}
