import { Avatar, Section } from '@/components/ui';

import { formatTimestampBR, sealedViewLabels } from '../../../i18n/cases';
import type { Confidentiality } from '../CaseConfidentialityPanel';
import LongList from './LongList';

type View = Confidentiality['views'][number];

function ViewItem({ view: { user_name, surface, viewed_at } }: { view: View }) {
    return (
        <li className="grid grid-cols-[1.625rem_minmax(0,1fr)_auto] items-center gap-x-3 py-2.5 text-sm">
            <Avatar name={user_name ?? ''} />
            <p className="min-w-0">
                <span className="font-medium text-foreground">{user_name ?? 'Usuário removido'}</span>
                <span className="text-foreground-muted"> · {sealedViewLabels[surface] ?? 'Outra tela'}</span>
            </p>
            <time dateTime={viewed_at} className="text-xs text-foreground-muted tabular-nums">
                {formatTimestampBR(viewed_at)}
            </time>
        </li>
    );
}

/** Who opened the sealed case, where and when (#99). */
export default function AccessLog({ views }: { views: View[] }) {
    return (
        <Section
            id="case-access-log"
            title="Registro de acessos"
            description="Quem abriu este processo sigiloso, em que tela e quando. Os mais recentes primeiro."
        >
            {views.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhum acesso registrado.</p>
            ) : (
                <LongList
                    as="ol"
                    label="Últimos acessos a este processo sigiloso"
                    items={views.map((view, index) => ({ view, key: `${view.viewed_at}-${index}` }))}
                    className="-my-2.5 divide-y divide-border"
                >
                    {({ view, key }) => <ViewItem key={key} view={view} />}
                </LongList>
            )}
        </Section>
    );
}
