import { useAssistantState } from './context';

/** Says once that a plan is ready, or that a task ended. Progress is never announced. */
export function Announcer() {
    const news = useAssistantState((state) => state.news);
    return (
        <p role="status" aria-live="polite" data-assistant="announcer" className="sr-only">
            {news && <span key={news.id}>{news.words}</span>}
        </p>
    );
}
