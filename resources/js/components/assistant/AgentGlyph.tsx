import type { NavIconName } from '../../layouts/erp/nav';
import { NavIcon } from '../../layouts/erp/NavIcons';
import { cn } from '../ui/cn';

type Look = { icon: NavIconName; tint: string };

const TINTS = {
    blue: 'bg-info-subtle text-info-emphasis',
    amber: 'bg-warning-subtle text-warning-emphasis',
    green: 'bg-accent/18 text-accent',
    lime: 'bg-gold-subtle text-gold-emphasis',
    grey: 'bg-neutral-subtle text-neutral-emphasis',
    forest: 'bg-primary/14 text-primary',
};

/** One line icon and one tint per agent, the same everywhere the agent appears. */
const LOOKS: Record<string, Look> = {
    processo: { icon: 'briefcase', tint: TINTS.blue },
    prazos: { icon: 'clock', tint: TINTS.amber },
    documentos: { icon: 'folder', tint: TINTS.grey },
    financeiro: { icon: 'wallet', tint: TINTS.green },
    agenda: { icon: 'calendar', tint: TINTS.lime },
    atendimento: { icon: 'message', tint: TINTS.forest },
    pesquisa: { icon: 'book', tint: TINTS.lime },
    revisao_contratual: { icon: 'scroll', tint: TINTS.lime },
    resposta_lgpd: { icon: 'shield', tint: TINTS.grey },
    resumo_publicacoes: { icon: 'newspaper', tint: TINTS.blue },
};

const OTHER: Look = { icon: 'sparkles', tint: TINTS.grey };

export function AgentGlyph({ type, className }: { type: string; className?: string }) {
    const { icon, tint } = LOOKS[type] ?? OTHER;
    return (
        <span
            aria-hidden="true"
            className={cn(
                'grid size-5 shrink-0 place-items-center rounded-full transition-colors duration-300',
                tint,
                className,
            )}
        >
            <NavIcon name={icon} className="size-3 stroke-[2.2]" />
        </span>
    );
}

const once = (types: string[]) => [...new Set(types)];

/** 20 px each, 3 px of it under the next one. */
export const stackWidth = (types: string[]) => once(types).length * 17 + 3;

type AgentStackProps = { types: string[]; hidden?: boolean; className?: string };

/** The agents of a plan, each once, laid one over the other as people in a group are. */
export function AgentStack({ types, hidden = false, className }: AgentStackProps) {
    return (
        <span
            aria-hidden="true"
            className={cn(
                'flex -space-x-[3px] transition-opacity duration-200 ease-out',
                hidden && 'opacity-0',
                className,
            )}
        >
            {once(types).map((type) => (
                <AgentGlyph key={type} type={type} className="ring-[1.5px] ring-surface" />
            ))}
        </span>
    );
}
