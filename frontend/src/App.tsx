import React, { useEffect, useState } from 'react';
import ReportPage from './components/ReportPage';

const BFF_URL = process.env.REACT_APP_BFF_URL || 'http://localhost:8081';

export interface UserInfo {
  user_id: string;
  username: string;
  email: string | null;
  roles: string[];
}

const App: React.FC = () => {
  const [user, setUser] = useState<UserInfo | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    fetch(`${BFF_URL}/me`, { credentials: 'include' })
      .then((res) => {
        if (res.status === 401) {
          setUser(null);
          return null;
        }
        return res.json();
      })
      .then((data) => {
        if (data) setUser(data);
      })
      .catch(() => setUser(null))
      .finally(() => setLoading(false));
  }, []);

  if (loading) {
    return (
      <div className="flex items-center justify-center min-h-screen bg-gray-100">
        <p className="text-gray-500">Loading...</p>
      </div>
    );
  }

  if (!user) {
    return (
      <div className="flex flex-col items-center justify-center min-h-screen bg-gray-100">
        <button
          onClick={() => { window.location.href = `${BFF_URL}/login`; }}
          className="px-4 py-2 bg-blue-500 text-white rounded hover:bg-blue-600"
        >
          Login
        </button>
      </div>
    );
  }

  return (
    <div className="App">
      <ReportPage user={user} bffUrl={BFF_URL} />
    </div>
  );
};

export default App;