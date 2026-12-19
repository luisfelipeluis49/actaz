import { useState } from 'react';

import { Button, Card, CardContent, CardDescription, CardHeader, CardTitle, Input } from '../../ui';
import { warningOutline } from '../AdmUi';
import { relaxSodRule, restoreSodRule, type SodOverrideRow, type SodRuleSpec } from './model';

type Relaxing = {
    ruleKey: string | null;
    justification: string;
    setJustification: (value: string) => void;
    start: (ruleKey: string) => void;
    cancel: () => void;
};

function useRelaxing(): Relaxing {
    const [ruleKey, setRuleKey] = useState<string | null>(null);
    const [justification, setJustification] = useState('');
    const cancel = () => {
        setRuleKey(null);
        setJustification('');
    };
    return { ruleKey, justification, setJustification, start: setRuleKey, cancel };
}

function RelaxForm({ rule, relaxing }: { rule: SodRuleSpec; relaxing: Relaxing }) {
    return (
        <div className="flex flex-col items-end gap-1.5">
            <div className="w-64 max-w-full">
                <Input
                    type="text"
                    aria-label={`Justificativa para ${rule.title_pt}`}
                    placeholder="Justificativa (mín. 10 caracteres)"
                    value={relaxing.justification}
                    onChange={(e) => relaxing.setJustification(e.target.value)}
                />
            </div>
            <div className="flex flex-wrap justify-end gap-1.5">
                <Button size="sm" onClick={() => relaxSodRule(rule.key, relaxing.justification, relaxing.cancel)}>
                    Salvar flexibilização
                </Button>
                <Button variant="secondary" size="sm" onClick={relaxing.cancel}>
                    Cancelar
                </Button>
            </div>
        </div>
    );
}

function RuleControl({
    rule,
    override,
    relaxing,
}: {
    rule: SodRuleSpec;
    override?: SodOverrideRow;
    relaxing: Relaxing;
}) {
    if (override) {
        return (
            <Button variant="secondary" size="sm" onClick={() => restoreSodRule(rule.key)}>
                Restaurar regra
            </Button>
        );
    }
    if (relaxing.ruleKey === rule.key) return <RelaxForm rule={rule} relaxing={relaxing} />;
    return (
        <button type="button" onClick={() => relaxing.start(rule.key)} className={warningOutline}>
            Flexibilizar
        </button>
    );
}

function RuleItem({ rule, override, relaxing }: { rule: SodRuleSpec; override?: SodOverrideRow; relaxing: Relaxing }) {
    return (
        <li className="flex flex-wrap items-start justify-between gap-4 py-3">
            <div className="max-w-2xl">
                <p className="text-sm font-medium text-foreground">{rule.title_pt}</p>
                <p className="text-xs text-foreground-muted">{rule.description_pt}</p>
                {override && (
                    <p className="mt-1 text-xs font-medium text-warning">
                        Flexibilizada — Justificativa: {override.justification}
                    </p>
                )}
            </div>
            <RuleControl rule={rule} override={override} relaxing={relaxing} />
        </li>
    );
}

/** Segregation-of-duties rules; a solo firm's administrator may relax one with a justification. */
export function SodRules({ rules, overrides }: { rules: SodRuleSpec[]; overrides: SodOverrideRow[] }) {
    const relaxing = useRelaxing();
    return (
        <Card as="section">
            <CardHeader>
                <CardTitle as="h2">Segregação de Funções (SoD)</CardTitle>
                <CardDescription>
                    Regras fixas aplicadas no servidor. Em escritórios individuais, o administrador pode flexibilizar
                    uma regra mediante justificativa registrada em auditoria.
                </CardDescription>
            </CardHeader>
            <CardContent>
                <ul className="divide-y divide-border">
                    {rules.map((rule) => (
                        <RuleItem
                            key={rule.key}
                            rule={rule}
                            override={overrides.find((o) => o.rule_key === rule.key)}
                            relaxing={relaxing}
                        />
                    ))}
                </ul>
            </CardContent>
        </Card>
    );
}
