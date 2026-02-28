-- Тестовые данные CRM

INSERT INTO public.clients (user_id, full_name, email) VALUES
    (1, 'John Doe', 'john@example.com'),
    (2, 'Jane Smith', 'jane@example.com'),
    (3, 'Alex Johnson', 'alex@example.com')
ON CONFLICT DO NOTHING;

INSERT INTO public.orders (client_id, prosthesis_id, order_date, status) VALUES
    (1, 101, CURRENT_DATE - INTERVAL '6 months', 'delivered'),
    (1, 102, CURRENT_DATE - INTERVAL '3 months', 'delivered'),
    (2, 201, CURRENT_DATE - INTERVAL '5 months', 'delivered'),
    (3, 301, CURRENT_DATE - INTERVAL '4 months', 'delivered'),
    (3, 302, CURRENT_DATE - INTERVAL '1 month', 'in_production')
ON CONFLICT DO NOTHING;

INSERT INTO public.telemetry (prosthesis_id, recorded_at, response_ms, movements, errors, battery_pct, signal_quality) VALUES
    (101, CURRENT_DATE - INTERVAL '1 day' + INTERVAL '10 hours', 85.3,  1200, 2, 92.5, 0.88),
    (101, CURRENT_DATE - INTERVAL '1 day' + INTERVAL '11 hours', 90.1,  1350, 1, 88.0, 0.85),
    (101, CURRENT_DATE + INTERVAL '10 hours', 78.5,  1100, 0, 95.0, 0.91),
    (102, CURRENT_DATE - INTERVAL '1 day' + INTERVAL '10 hours', 92.0,  980,  3, 80.0, 0.82),
    (102, CURRENT_DATE + INTERVAL '10 hours', 88.7,  1050, 1, 85.5, 0.87),
    (201, CURRENT_DATE - INTERVAL '1 day' + INTERVAL '10 hours', 75.2,  1500, 0, 97.0, 0.93),
    (201, CURRENT_DATE + INTERVAL '10 hours', 79.8,  1420, 1, 93.0, 0.90),
    (301, CURRENT_DATE - INTERVAL '1 day' + INTERVAL '10 hours', 95.0,  800,  4, 78.0, 0.79),
    (301, CURRENT_DATE + INTERVAL '10 hours', 91.3,  850,  2, 82.0, 0.83),
    (302, CURRENT_DATE - INTERVAL '1 day' + INTERVAL '10 hours', 70.5,  1600, 0, 98.0, 0.95),
    (302, CURRENT_DATE + INTERVAL '10 hours', 72.1,  1550, 0, 96.5, 0.94)
ON CONFLICT DO NOTHING;
