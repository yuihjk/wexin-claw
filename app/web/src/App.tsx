import { Route, Router } from '@solidjs/router'
import './App.css'
import ChannelQrPage from './pages/ChannelQrPage'
import ControlConsole from './pages/ControlConsole'

function App() {
  return (
    <Router>
      <Route path="/" component={ControlConsole} />
      <Route path="/channel_qr" component={ChannelQrPage} />
      <Route path="*404" component={ControlConsole} />
    </Router>
  )
}

export default App
