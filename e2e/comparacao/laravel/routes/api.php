<?php

use App\Http\Controllers\Loja;
use Illuminate\Support\Facades\Route;

Route::get('/produtos', [Loja::class, 'lista']);
Route::post('/pedidos', [Loja::class, 'pede']);
