// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
// The web service of bench/web in Go: fasthttp, and pgx with its pool.
// Statements of one request travel together, in one batch.
package main

import (
	"context"
	"encoding/json"
	"fmt"
	"log"
	"math/rand/v2"
	"os"
	"slices"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"
	"github.com/valyala/fasthttp"
)

const (
	rows  = 10000
	read  = "select id, random_number from world where id = $1"
	write = "update world set random_number = w.n from unnest($1::int[], $2::int[]) w(id, n) where world.id = w.id"
)

type message struct {
	Message string `json:"message"`
}

type world struct {
	ID           int32 `json:"id"`
	RandomNumber int32 `json:"randomNumber"`
}

var pool *pgxpool.Pool

func randomID() int32 { return rand.Int32N(rows) + 1 }

func find(ctx context.Context, id int32) (w world, err error) {
	err = pool.QueryRow(ctx, read, id).Scan(&w.ID, &w.RandomNumber)
	return w, err
}

func findAll(ctx context.Context, ids []int32) ([]world, error) {
	batch := &pgx.Batch{}
	for _, id := range ids {
		batch.Queue(read, id)
	}
	results := pool.SendBatch(ctx, batch)
	defer results.Close()
	found := make([]world, len(ids))
	for i := range found {
		if err := results.QueryRow().Scan(&found[i].ID, &found[i].RandomNumber); err != nil {
			return nil, err
		}
	}
	return found, results.Close()
}

// Reads the rows, gives each a new number, and writes them in one statement.
func change(ctx context.Context, n int) ([]world, error) {
	ids := make([]int32, 0, n)
	for len(ids) < n {
		if id := randomID(); !slices.Contains(ids, id) {
			ids = append(ids, id)
		}
	}
	slices.Sort(ids)
	found, err := findAll(ctx, ids)
	if err != nil {
		return nil, err
	}
	numbers := make([]int32, n)
	for i := range found {
		numbers[i] = randomID()
		found[i].RandomNumber = numbers[i]
	}
	_, err = pool.Exec(ctx, write, ids, numbers)
	return found, err
}

func wanted(ctx *fasthttp.RequestCtx) int {
	n, _ := ctx.QueryArgs().GetUint("n")
	return min(max(n, 1), 500)
}

func answer(ctx *fasthttp.RequestCtx, x any, err error) {
	var body []byte
	if err == nil {
		body, err = json.Marshal(x)
	}
	if err != nil {
		ctx.Error(err.Error(), 500)
		return
	}
	ctx.SetContentType("application/json")
	ctx.SetBody(body)
}

func handle(ctx *fasthttp.RequestCtx) {
	switch string(ctx.Path()) {
	case "/json":
		answer(ctx, message{"Hello, World!"}, nil)
	case "/db":
		w, err := find(ctx, randomID())
		answer(ctx, w, err)
	case "/queries":
		ids := make([]int32, wanted(ctx))
		for i := range ids {
			ids[i] = randomID()
		}
		found, err := findAll(ctx, ids)
		answer(ctx, found, err)
	case "/updates":
		changed, err := change(ctx, wanted(ctx))
		answer(ctx, changed, err)
	default:
		ctx.Error("not found", 404)
	}
}

func main() {
	config, err := pgxpool.ParseConfig(fmt.Sprintf("postgres://bench@127.0.0.1:%s/bench?sslmode=disable&pool_max_conns=32", os.Getenv("DB_PORT")))
	if err != nil {
		log.Fatal(err)
	}
	if pool, err = pgxpool.NewWithConfig(context.Background(), config); err != nil {
		log.Fatal(err)
	}
	log.Fatal(fasthttp.ListenAndServe("127.0.0.1:"+os.Getenv("PORT"), handle))
}
