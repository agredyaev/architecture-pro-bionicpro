import React, { useState } from 'react';
import { UserInfo } from '../App';

interface ReportPageProps {
  user: UserInfo;
  bffUrl: string;
}

interface ReportEntry {
  prosthesis_id: number;
  report_date: string;
  avg_response_ms: number;
  total_movements: number;
  error_count: number;
  battery_avg_pct: number;
  signal_quality: number;
  crm_client_name: string;
  crm_order_date: string;
}

type ReportState = 'idle' | 'loading' | 'report_ready' | 'unavailable' | 'unauthorized' | 'error';

const todayStr = () => new Date().toISOString().slice(0, 10);

const ReportPage: React.FC<ReportPageProps> = ({ user, bffUrl }) => {
  const [state, setState] = useState<ReportState>('idle');
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [reportUrl, setReportUrl] = useState<string | null>(null);
  const [cacheHit, setCacheHit] = useState<boolean>(false);
  const [dateFrom, setDateFrom] = useState(todayStr());
  const [dateTo, setDateTo] = useState(todayStr());

  const downloadReport = async () => {
    try {
      setState('loading');
      setErrorMsg(null);
      setReportUrl(null);

      const params = new URLSearchParams({ date_from: dateFrom, date_to: dateTo });
      const response = await fetch(`${bffUrl}/api/reports?${params}`, {
        credentials: 'include',
      });

      if (response.status === 401) {
        setState('unauthorized');
        window.location.href = `${bffUrl}/login`;
        return;
      }

      if (response.status === 422) {
        setState('unavailable');
        setErrorMsg('Report data is not yet available for the requested period.');
        return;
      }

      if (!response.ok) {
        const body = await response.json().catch(() => ({}));
        setState('error');
        setErrorMsg(body.error || `Error: ${response.status}`);
        return;
      }

      const xCacheStatus = response.headers.get('X-Cache-Status');
      setCacheHit(xCacheStatus === 'HIT');

      const data = await response.json();
      setReportUrl(data.report_url || null);
      setState('report_ready');
    } catch (err) {
      setState('error');
      setErrorMsg(err instanceof Error ? err.message : 'An error occurred');
    }
  };

  const handleLogout = async () => {
    await fetch(`${bffUrl}/logout`, {
      method: 'POST',
      credentials: 'include',
    });
    window.location.reload();
  };

  return (
    <div className="flex flex-col items-center justify-center min-h-screen bg-gray-100">
      <div className="p-8 bg-white rounded-lg shadow-md w-full max-w-lg">
        <div className="flex justify-between items-center mb-6">
          <h1 className="text-2xl font-bold">Usage Reports</h1>
          <button
            onClick={handleLogout}
            className="text-sm text-gray-500 hover:text-gray-700 underline"
          >
            Logout
          </button>
        </div>

        <p className="text-sm text-gray-600 mb-4">
          Logged in as <span className="font-medium">{user.username}</span>
        </p>

        <div className="flex gap-4 mb-4">
          <label className="flex flex-col text-sm text-gray-600">
            Date from
            <input
              type="date"
              value={dateFrom}
              onChange={(e) => setDateFrom(e.target.value)}
              className="mt-1 px-2 py-1 border rounded"
            />
          </label>
          <label className="flex flex-col text-sm text-gray-600">
            Date to
            <input
              type="date"
              value={dateTo}
              onChange={(e) => setDateTo(e.target.value)}
              className="mt-1 px-2 py-1 border rounded"
            />
          </label>
        </div>

        <button
          onClick={downloadReport}
          disabled={state === 'loading'}
          className={`w-full px-4 py-2 bg-blue-500 text-white rounded hover:bg-blue-600 ${
            state === 'loading' ? 'opacity-50 cursor-not-allowed' : ''
          }`}
        >
          {state === 'loading' ? 'Generating Report...' : 'Download Report'}
        </button>

        {state === 'report_ready' && reportUrl && (
          <div className="mt-4">
            <div className="p-4 bg-green-100 text-green-700 rounded mb-3">
              <p className="font-medium">Report ready</p>
              <p className="text-xs mt-1">
                Cache: {cacheHit ? 'HIT' : 'MISS'}
              </p>
            </div>
            <a
              href={reportUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="block w-full px-4 py-2 bg-green-500 text-white text-center rounded hover:bg-green-600"
            >
              Open Report (JSON)
            </a>
            <p className="text-xs text-gray-400 mt-2 break-all">
              Link expires in 120 seconds.
            </p>
          </div>
        )}

        {state === 'report_ready' && !reportUrl && (
          <div className="mt-4 p-4 bg-yellow-100 text-yellow-700 rounded">
            No report data found for the selected period.
          </div>
        )}

        {(state === 'unavailable' || state === 'error') && errorMsg && (
          <div className="mt-4 p-4 bg-red-100 text-red-700 rounded">
            {errorMsg}
          </div>
        )}
      </div>
    </div>
  );
};

export default ReportPage;