import {
  useEffect,
  useRef,
  type MouseEvent,
  type PropsWithChildren,
} from "react";

export function SettingsSection({
  title,
  description,
  children,
}: PropsWithChildren<{ title: string; description: string }>) {
  const sectionRef = useRef<HTMLDetailsElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const animationRef = useRef<Animation | null>(null);

  useEffect(
    () => () => {
      const animation = animationRef.current;
      animationRef.current = null;
      animation?.cancel();
    },
    [],
  );

  function toggle(event: MouseEvent<HTMLElement>) {
    const section = sectionRef.current;
    const content = contentRef.current;
    if (!section || !content) return;
    event.preventDefault();

    const expanding = animationRef.current
      ? section.hasAttribute("data-closing")
      : !section.open;
    const height = section.open ? content.getBoundingClientRect().height : 0;
    const opacity = section.open ? getComputedStyle(content).opacity : "0";
    animationRef.current?.cancel();
    animationRef.current = null;
    const summary = event.currentTarget;
    if (!expanding && content.contains(document.activeElement)) summary.focus();

    const finish = () => {
      section.open = expanding;
      section.removeAttribute("data-closing");
      summary.removeAttribute("aria-expanded");
      content.inert = !expanding;
    };

    if (
      window.matchMedia("(prefers-reduced-motion: reduce)").matches ||
      typeof content.animate !== "function"
    ) {
      finish();
      return;
    }

    section.open = true;
    section.toggleAttribute("data-closing", !expanding);
    summary.setAttribute("aria-expanded", String(expanding));
    content.inert = !expanding;

    const animation = content.animate(
      [
        { height: `${height}px`, opacity },
        {
          height: expanding
            ? `${content.getBoundingClientRect().height}px`
            : "0px",
          opacity: expanding ? "1" : "0",
        },
      ],
      { duration: 200, easing: "ease", fill: "both" },
    );
    animationRef.current = animation;
    animation.onfinish = () => {
      if (animationRef.current !== animation) return;
      animationRef.current = null;
      finish();
      animation.cancel();
    };
  }

  return (
    <details
      className="panel settings-section"
      ref={sectionRef}
      onToggle={(event) => {
        if (
          event.target === event.currentTarget &&
          !animationRef.current &&
          contentRef.current
        ) {
          contentRef.current.inert = !event.currentTarget.open;
        }
      }}
    >
      <summary onClick={toggle}>
        <span className="settings-section-label">
          <strong>{title}</strong>
          <span>{description}</span>
        </span>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="m9 5 7 7-7 7" />
        </svg>
      </summary>
      <div className="settings-section-content" ref={contentRef}>
        {children}
      </div>
    </details>
  );
}
