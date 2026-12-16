<!-- Decorative Clanker/Roger pixel-art watermark backdrop for the composer in /clank mode. -->
<div class="clank-backdrop" aria-hidden="true">
  <svg
    class="clank-backdrop-logo"
    viewBox="0 0 16 14"
    shape-rendering="crispEdges"
    focusable="false"
    aria-hidden="true"
  >
    <!-- Main brass-amber body & visor bar -->
    <g fill="#d49a24">
      <rect x="3" y="0" width="2" height="2" />
      <rect x="11" y="0" width="2" height="2" />
      <rect x="4" y="2" width="1" height="1" />
      <rect x="11" y="2" width="1" height="1" />
      <rect x="5" y="3" width="1" height="1" />
      <rect x="10" y="3" width="1" height="1" />
      <rect x="3" y="4" width="2" height="1" />
      <rect x="7" y="4" width="2" height="1" />
      <rect x="11" y="4" width="1" height="1" />
      <rect x="13" y="4" width="1" height="1" />
      <rect x="3" y="5" width="11" height="1" />
      <rect x="0" y="6" width="1" height="3" />
      <rect x="2" y="6" width="1" height="3" />
      <rect x="13" y="6" width="1" height="3" />
      <rect x="15" y="6" width="1" height="3" />
      <rect x="4" y="7" width="8" height="1" />
      <rect x="2" y="9" width="12" height="3" />
      <rect x="3" y="12" width="9" height="1" />
      <rect x="4" y="13" width="7" height="1" />
    </g>
    <!-- Deep umber shading -->
    <g fill="#45220d">
      <rect x="5" y="4" width="2" height="1" />
      <rect x="9" y="4" width="2" height="1" />
      <rect x="12" y="4" width="1" height="1" />
      <rect x="0" y="9" width="2" height="2" />
      <rect x="14" y="9" width="2" height="2" />
      <rect x="2" y="12" width="1" height="1" />
      <rect x="12" y="12" width="2" height="1" />
      <rect x="2" y="13" width="2" height="1" />
      <rect x="11" y="13" width="3" height="1" />
    </g>
    <!-- Top-left brass highlight -->
    <rect x="2" y="4" width="1" height="2" fill="#ead292" />
    <!-- Recessed visor frame -->
    <g fill="#151619">
      <rect x="3" y="6" width="10" height="1" />
      <rect x="3" y="7" width="1" height="1" />
      <rect x="12" y="7" width="1" height="1" />
      <rect x="3" y="8" width="10" height="1" />
    </g>
  </svg>
</div>

<style>
  .clank-backdrop {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    overflow: hidden;
    pointer-events: none;
    user-select: none;
    background: radial-gradient(
      ellipse 72% 145% at 92% 52%,
      rgba(217, 155, 82, 0.14),
      transparent 74%
    );
    animation: clank-backdrop-in var(--dur-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .clank-backdrop-logo {
    position: absolute;
    right: 18px;
    top: 50%;
    width: 96px;
    height: 84px;
    transform: translateY(-50%) rotate(-4deg);
    opacity: var(--clank-logo-opacity, 0.17);
  }

  @container composer (max-width: 420px) {
    .clank-backdrop-logo {
      right: 12px;
      width: 76px;
      height: 66px;
    }
  }

  @keyframes clank-backdrop-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .clank-backdrop {
      animation: none;
    }
  }
</style>
