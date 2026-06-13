import { useNavigate } from '@solidjs/router'

function ChannelQrPage() {
  const navigate = useNavigate()

  function enterMainPage() {
    navigate('/')
  }

  function handleDebugKey(event: KeyboardEvent) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault()
      enterMainPage()
    }
  }

  return (
    <main class="qr-page">
      <div class="qr-stack">
        <section class="qr-card" aria-label="Channel QR code">
          <QrCode />
        </section>
        <div
          class="debug-enter"
          role="button"
          tabIndex={0}
          onClick={enterMainPage}
          onKeyDown={handleDebugKey}
        >
          进入
        </div>
      </div>
    </main>
  )
}

function QrCode() {
  return (
    <svg class="qr-code" viewBox="0 0 29 29" role="img" aria-label="QR code">
      <rect width="29" height="29" fill="#ffffff" />
      <QrFinder x={2} y={2} />
      <QrFinder x={20} y={2} />
      <QrFinder x={2} y={20} />
      {[
        [11, 2], [13, 2], [16, 2], [18, 2],
        [10, 3], [12, 3], [16, 3],
        [11, 4], [15, 4], [17, 4],
        [10, 5], [13, 5], [18, 5],
        [11, 7], [14, 7], [16, 7], [18, 7],
        [8, 10], [10, 10], [11, 10], [14, 10], [17, 10], [20, 10],
        [2, 11], [4, 11], [7, 11], [12, 11], [15, 11], [19, 11], [23, 11], [25, 11],
        [9, 12], [13, 12], [14, 12], [18, 12], [21, 12], [26, 12],
        [3, 13], [6, 13], [8, 13], [10, 13], [16, 13], [20, 13], [22, 13], [24, 13],
        [11, 14], [12, 14], [15, 14], [17, 14], [18, 14], [25, 14],
        [2, 15], [5, 15], [7, 15], [9, 15], [13, 15], [19, 15], [21, 15], [23, 15],
        [10, 16], [14, 16], [15, 16], [18, 16], [22, 16], [26, 16],
        [8, 17], [11, 17], [13, 17], [17, 17], [20, 17], [24, 17],
        [9, 18], [12, 18], [16, 18], [19, 18], [21, 18], [25, 18],
        [11, 20], [13, 20], [15, 20], [17, 20],
        [10, 21], [14, 21], [18, 21],
        [12, 22], [16, 22], [20, 22], [23, 22], [26, 22],
        [10, 23], [11, 23], [15, 23], [18, 23], [22, 23], [25, 23],
        [12, 24], [14, 24], [17, 24], [20, 24], [24, 24], [26, 24],
        [10, 25], [13, 25], [16, 25], [19, 25], [21, 25],
        [11, 26], [15, 26], [18, 26], [22, 26], [25, 26],
      ].map(([x, y]) => (
        <rect x={x} y={y} width="1" height="1" fill="#0b1220" />
      ))}
    </svg>
  )
}

function QrFinder(props: { x: number; y: number }) {
  return (
    <g>
      <rect x={props.x} y={props.y} width="7" height="7" fill="#0b1220" />
      <rect x={props.x + 1} y={props.y + 1} width="5" height="5" fill="#ffffff" />
      <rect x={props.x + 2} y={props.y + 2} width="3" height="3" fill="#0b1220" />
    </g>
  )
}

export default ChannelQrPage
