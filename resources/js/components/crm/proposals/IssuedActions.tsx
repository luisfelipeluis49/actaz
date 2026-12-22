import { Link, router } from '@inertiajs/react';
import { useState } from 'react';

import { issuedText as text, proposalText } from '../../../i18n/proposals';
import { Button, buttonClasses, Menu, useConfirm } from '../../ui';

type Step = 'aceitar' | 'recusar' | 'revisar';

type ActionsProps = {
    number: number;
    /** Address of this version. */
    href: string;
    canAnswer: boolean;
    canRevise: boolean;
    /** Why the last step was refused. */
    onRefused: (reason: string) => void;
};

function useSteps({ href, onRefused }: Pick<ActionsProps, 'href' | 'onRefused'>) {
    const [busy, setBusy] = useState<Step | null>(null);
    const take = (step: Step) =>
        router.post(
            `${href}/${step}`,
            {},
            {
                errorBag: step,
                preserveScroll: 'errors',
                onStart: () => {
                    onRefused('');
                    setBusy(step);
                },
                onError: (errors) => onRefused(Object.values(errors).join(' ')),
                onFinish: () => setBusy(null),
            },
        );
    return { busy, take };
}

/** The client's answer is asked twice: it cannot be taken back. */
function useAnswer(number: number, take: (step: Step) => void) {
    const confirm = useConfirm();
    const accepting = { title: text.acceptTitle(number), description: text.acceptNote, confirmLabel: text.accept };
    const rejecting = { title: text.rejectTitle(number), description: text.rejectNote, confirmLabel: text.reject };
    const accept = async () => (await confirm(accepting)) && take('aceitar');
    const reject = async () => (await confirm({ ...rejecting, tone: 'danger' })) && take('recusar');
    return { accept, reject };
}

/** What can still happen to an issued proposal. */
export function IssuedActions({ number, href, canAnswer, canRevise, onRefused }: ActionsProps) {
    const { busy, take } = useSteps({ href, onRefused });
    const { accept, reject } = useAnswer(number, take);
    const print = { label: proposalText.printView, href: `${href}/imprimir` };
    const revise = canRevise && { label: text.revise, onSelect: () => take('revisar') };
    if (!canAnswer) {
        return (
            <>
                <Link href={print.href} className={buttonClasses('secondary')}>
                    {print.label}
                </Link>
                {revise && (
                    <Button loading={busy === 'revisar'} onClick={revise.onSelect}>
                        {revise.label}
                    </Button>
                )}
            </>
        );
    }
    const refuse = { label: text.reject, onSelect: reject, tone: 'danger', separated: true } as const;
    return (
        <>
            <Menu
                label={text.more}
                trigger={<Button variant="secondary">{text.more}</Button>}
                items={[print, revise, refuse]}
            />
            <Button loading={busy === 'aceitar'} onClick={accept}>
                {text.accept}
            </Button>
        </>
    );
}
