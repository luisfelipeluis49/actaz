import { Link } from '@inertiajs/react';

import { financeText } from '../../../../i18n/finance';
import { Button, buttonClasses, Dialog, Notice } from '../../../ui';
import { useFinanceAccess } from '../permissions';
import type { FinanceTitle, OwnTitles } from '../titles-types';

const text = financeText.ownTitle;

type OwnTitleDialogProps = {
    title: FinanceTitle;
    /** What the person asked to do. */
    task: 'settle' | 'cancel';
    own: OwnTitles;
    onClose: () => void;
};

/** Stands in the place of the form: the server would refuse it, whatever is typed. */
export function OwnTitleDialog({ title, task, own, onClose }: OwnTitleDialogProps) {
    const { isAdministrator } = useFinanceAccess();
    const relax = isAdministrator && (
        <Link href="/adm/users" className={buttonClasses('secondary')}>
            {text.openRules}
        </Link>
    );
    const footer = (
        <>
            {relax}
            <Button onClick={onClose}>{text.understood}</Button>
        </>
    );
    return (
        <Dialog
            open
            onClose={onClose}
            title={task === 'cancel' ? text.cancelTitle : text.settleTitle[title.kind]}
            description={[title.description, title.contact_name].filter(Boolean).join(' · ')}
            footer={footer}
        >
            <Notice tone="warning" title={text.reason[task]}>
                <p className="mt-1">{text.rule[task]}</p>
                {own.alone_ids.includes(title.id) && <p className="mt-1">{text.nobodyElse}</p>}
                <p className="mt-1">{isAdministrator ? text.administratorWay : text.askAdministrator}</p>
            </Notice>
        </Dialog>
    );
}
