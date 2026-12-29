function bench(n)
  local s = 0
  for i = 0, n - 1 do
    s = s + i % 7
  end
  return s
end
