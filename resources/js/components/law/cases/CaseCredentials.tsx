import { Link } from '@inertiajs/react';

import { buttonClasses } from '@/components/ui';

import type { Confidentiality } from '../CaseConfidentialityPanel';
import CredentialReveal from '../CredentialReveal';
import PanelBlock from './PanelBlock';

/** Court-portal credentials linked to the case, each revealed on demand (audited). */
export default function CaseCredentials({ credentials }: { credentials: Confidentiality['credentials'] }) {
    return (
        <PanelBlock
            title="Credenciais de portais"
            end={
                <Link href="/erp/juridico/cofre" className={buttonClasses('ghost', 'sm', '-mr-3.5')}>
                    Abrir o cofre
                </Link>
            }
        >
            {credentials.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhuma credencial vinculada a este caso.</p>
            ) : (
                <ul className="-mb-3 divide-y divide-border">
                    {credentials.map(({ id, portal_name, court_ref }) => (
                        <li key={id} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 py-3">
                            <p className="text-sm font-medium text-foreground">
                                {portal_name}
                                {court_ref && (
                                    <span className="ml-1.5 text-xs font-normal text-foreground-muted">
                                        {court_ref}
                                    </span>
                                )}
                            </p>
                            <CredentialReveal credentialId={id} portalName={portal_name} />
                        </li>
                    ))}
                </ul>
            )}
        </PanelBlock>
    );
}
