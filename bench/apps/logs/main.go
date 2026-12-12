// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// logs in Go, written as main.dovy is: strings.Split, a map of route
// structs, a sorted slice of latencies.

package main

import (
	"fmt"
	"os"
	"sort"
	"strconv"
	"strings"
)

type Route struct {
	name                        string
	count, errors, total, worst int64
}

func log(size int64) string {
	methods := []string{"GET", "GET", "GET", "POST", "PUT", "DELETE"}
	paths := []string{"/api/users", "/api/orders", "/api/items", "/api/carts", "/static/app.js", "/health"}
	var text strings.Builder
	var x int64 = 1
	for i := int64(0); i < size; i++ {
		x = x * 48271 % 2147483647
		second := i * 86400 / size
		path := paths[x/120%6]
		roll := x / 7 % 100
		status := 503
		if roll < 90 {
			status = 200
		} else if roll < 94 {
			status = 404
		} else if roll < 97 {
			status = 500
		}
		micros := 100 + x/3%5000
		if status >= 500 {
			micros += 20000
		}
		fmt.Fprintf(&text, "2026-12-11T%02d:%02d:%02dZ host-%d ", second/3600, second/60%60, second%60, x%20)
		text.WriteString(methods[x/20%6])
		text.WriteString(" ")
		text.WriteString(path)
		if strings.HasPrefix(path, "/api/") {
			fmt.Fprintf(&text, "/%d", x/720%100000)
		}
		fmt.Fprintf(&text, " %d %d\n", status, micros)
	}
	return text.String()
}

func main() {
	var size int64 = 1000
	if len(os.Args) > 1 {
		size, _ = strconv.ParseInt(os.Args[1], 10, 64)
	}
	text := log(size)
	routes := map[string]*Route{}
	hosts := map[string]int64{}
	hours := make([]int64, 24)
	var latencies []int64
	var errors int64
	for _, line := range strings.Split(text, "\n") {
		if line == "" {
			continue
		}
		fields := strings.Split(line, " ")
		parts := strings.Split(fields[3], "/")
		path := fields[3]
		if len(parts) == 4 {
			path = "/" + parts[1] + "/" + parts[2] + "/:id"
		}
		key := fields[2] + " " + path
		status, _ := strconv.Atoi(fields[4])
		micros, _ := strconv.ParseInt(fields[5], 10, 64)
		route := routes[key]
		if route == nil {
			route = &Route{name: key}
			routes[key] = route
		}
		route.count++
		route.total += micros
		if micros > route.worst {
			route.worst = micros
		}
		if status >= 500 {
			route.errors++
			errors++
			hosts[fields[1]]++
		}
		hour, _ := strconv.Atoi(fields[0][11:13])
		hours[hour]++
		latencies = append(latencies, micros)
	}
	sort.Slice(latencies, func(i, j int) bool { return latencies[i] < latencies[j] })
	n := len(latencies)
	fmt.Println(n, len(routes), errors, latencies[n/2], latencies[n*99/100])
	busiest := make([]*Route, 0, len(routes))
	for _, r := range routes {
		busiest = append(busiest, r)
	}
	sort.Slice(busiest, func(i, j int) bool {
		a, b := busiest[i], busiest[j]
		if a.count != b.count {
			return a.count > b.count
		}
		return a.name < b.name
	})
	for _, r := range busiest[:min(5, len(busiest))] {
		fmt.Println(r.name, r.count, r.errors, r.total/r.count, r.worst)
	}
	worstHost, worstCount := "", int64(0)
	for host, c := range hosts {
		if c > worstCount || (c == worstCount && host < worstHost) {
			worstHost, worstCount = host, c
		}
	}
	hour := 0
	for h := 0; h < 24; h++ {
		if hours[h] > hours[hour] {
			hour = h
		}
	}
	fmt.Println(worstHost, worstCount, hour, hours[hour])
}
