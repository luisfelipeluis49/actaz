import { useState } from 'react';

import { teamText } from '../../../i18n/team';
import { Button } from '../../ui';
import type { MemberRow } from './model';
import { RemoveMemberDialog } from './RemoveMemberDialog';

const text = teamText.leftWork;

/** In the row of a removed member who is still responsible for open work (#519). */
export function LeftWork({ member }: { member: MemberRow }) {
    const [open, setOpen] = useState(false);
    return (
        <div className="flex flex-col items-end gap-1.5">
            <p className="max-w-64 text-right text-xs text-warning">{text.note}</p>
            <Button variant="secondary" size="sm" aria-label={text.openFor(member.name)} onClick={() => setOpen(true)}>
                {text.open}
            </Button>
            {open && (
                <div className="text-left">
                    <RemoveMemberDialog member={member} alreadyGone onClose={() => setOpen(false)} />
                </div>
            )}
        </div>
    );
}
