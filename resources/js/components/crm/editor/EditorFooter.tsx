import { useEffect, useRef } from 'react';

import { editorText as text } from '../../../i18n/crm-settings';
import { Swap } from '../../motion';
import { Button } from '../../ui';
import { Beside } from '../Beside';

type FooterProps = {
    formId: string;
    submit: string;
    unsaved: boolean;
    saving: boolean;
    /** Only for what exists and may go away. */
    remove?: { label: string; onClick: () => void; busy: boolean };
};

/** The actions of the entry that is open: removing it at one end, saving it at the other. */
export function EditorFooter({ formId, submit, unsaved, saving, remove }: FooterProps) {
    const settled = useRef(false);
    useEffect(() => {
        settled.current = true;
    }, []);
    return (
        <div className="flex items-center gap-3">
            {remove && (
                <Beside settled={settled} className="-ml-4.5">
                    <Button
                        variant="ghost"
                        className="!text-danger-emphasis"
                        loading={remove.busy}
                        onClick={remove.onClick}
                    >
                        {remove.label}
                    </Button>
                </Beside>
            )}
            <p role="status" className="ml-auto text-sm text-foreground-muted">
                <Swap value={unsaved}>{unsaved ? text.unsaved : ''}</Swap>
            </p>
            <Button type="submit" form={formId} loading={saving}>
                {submit}
            </Button>
        </div>
    );
}
