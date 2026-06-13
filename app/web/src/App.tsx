import { Navigate, Route, Router } from '@solidjs/router'
import './App.css'
import ChannelQrPage from './pages/ChannelQrPage'
import ControlConsole, {
  AgentConsolePage,
  ChannelConsolePage,
  CronConsolePage,
  HistoryConsolePage,
} from './pages/ControlConsole'

function App() {
  return (
    <Router>
      <Route path="/channel_qr" component={ChannelQrPage} />
      <Route path="/" component={ControlConsole}>
        <Route path="/" component={() => <Navigate href="/channel" />} />
        <Route path="/channel" component={ChannelConsolePage} />
        <Route path="/agent" component={AgentConsolePage} />
        <Route path="/history" component={HistoryConsolePage} />
        <Route path="/cron" component={CronConsolePage} />
        <Route path="*404" component={() => <Navigate href="/channel" />} />
      </Route>
    </Router>
  )
}

export default App
